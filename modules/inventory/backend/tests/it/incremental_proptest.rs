//! Property: for random sequences of receipts, issues, transfers (including two-way transfers
//! inside one document), back-dated inserts, re-dating, quantity changes, unposting and reposting,
//! the incrementally maintained cost equals
//! 1. the full recalculation (`inventory.costing.check` is ok, `inventory.costing.recalculate`
//!    changes nothing), and
//! 2. an independent reference model that replays all posted documents in moment order (a receipt
//!    covers the open shortages at its price and the issuing lines take the difference).

use std::collections::{HashMap, HashSet, VecDeque};

use crate::common::{Fx, fx_with, id_of};
use chrono::{Days, NaiveDate};
use engine::prelude::*;
use engine::testing::RpcError;
use proptest::prelude::*;

// ---- reference model (written independently of the crate) ------------------------------------

/// Moment `(date, seq)` the goods of a layer arrived at the enterprise (the receipt document).
type Arrival = Option<(NaiveDate, i64)>;

/// The line that issued units: `(document, line)`.
type Owner = (Id, i64);

/// Positions of provisional units: ranges `[lo, hi)` in units, in order.
type Ranges = Vec<(Qty, Qty)>;

/// Provisional units of the line `0` (it issued them beyond the stock) at positions `1`.
type MTag = (Owner, Ranges);

/// A model layer or portion: `(batch, arrival, qty, amount, provisional units)`.
type Part = (Option<Id>, Arrival, Qty, Amount, Vec<MTag>);

fn r_len(r: &Ranges) -> Qty {
    r.iter().map(|(a, b)| *b - *a).sum()
}

fn r_first(r: &mut Ranges, k: Qty) -> Ranges {
    let mut out = Vec::new();
    let mut k = k;
    while k.is_positive() && !r.is_empty() {
        let (a, b) = r[0];
        if b - a <= k {
            out.push((a, b));
            k -= b - a;
            r.drain(..1);
        } else {
            out.push((a, a + k));
            r[0].0 = a + k;
            k = Qty::ZERO;
        }
    }
    out
}

fn r_cut(r: &Ranges, other: &Ranges) -> (Ranges, Ranges) {
    // (r ∩ other, r \ other) by walking unit boundaries
    let mut inside = Vec::new();
    let mut outside = Vec::new();
    for &(a, b) in r {
        let mut cuts = vec![a, b];
        for &(c, d) in other {
            for x in [c, d] {
                if x > a && x < b {
                    cuts.push(x);
                }
            }
        }
        cuts.sort();
        cuts.dedup();
        for w in cuts.windows(2) {
            let (lo, hi) = (w[0], w[1]);
            if other.iter().any(|&(c, d)| c <= lo && hi <= d) {
                inside.push((lo, hi));
            } else {
                outside.push((lo, hi));
            }
        }
    }
    (inside, outside)
}

/// The positions of `onto` at the ranks the positions `sub` have in `from` (the `k`-th unit of
/// `from` stands for the `k`-th unit of `onto`).
fn r_map(from: &Ranges, onto: &Ranges, sub: &Ranges) -> Ranges {
    let mut out: Ranges = Vec::new();
    let mut rank = Qty::ZERO;
    for &(a, b) in from {
        for &(c, d) in sub {
            let (lo, hi) = (if a > c { a } else { c }, if b < d { b } else { d });
            if lo < hi {
                // the units of ranks [rank + lo − a, rank + hi − a) of `onto`
                let (r0, r1) = (rank + (lo - a), rank + (hi - a));
                let mut at = Qty::ZERO;
                for &(x, y) in onto {
                    let len = y - x;
                    let (p, q) = (
                        if r0 > at { r0 } else { at },
                        if r1 < at + len { r1 } else { at + len },
                    );
                    if p < q {
                        out.push((x + (p - at), x + (q - at)));
                    }
                    at += len;
                }
            }
        }
        rank += b - a;
    }
    r_norm(out)
}

/// Sorted, adjacent ranges joined.
fn r_norm(mut r: Ranges) -> Ranges {
    r.retain(|(a, b)| a < b);
    r.sort();
    let mut m: Ranges = Vec::new();
    for (a, b) in r {
        match m.last_mut() {
            Some(l) if a <= l.1 => l.1 = l.1.max(b),
            _ => m.push((a, b)),
        }
    }
    m
}

/// `len × take / whole` rounded to thousandths (the whole for the whole).
fn q_share(take: Qty, whole: Qty, len: Qty) -> Qty {
    if take >= whole || whole.is_zero() {
        len
    } else {
        Qty::new(len.decimal() * take.decimal() / whole.decimal())
    }
}

/// The share of the provisional units that leaves with `take` of `whole` units.
fn tags_take(tags: &mut Vec<MTag>, take: Qty, whole: Qty) -> Vec<MTag> {
    let mut out = Vec::new();
    for (src, r) in tags.iter_mut() {
        let k = q_share(take, whole, r_len(r));
        let got = r_first(r, k);
        if !got.is_empty() {
            out.push((*src, got));
        }
    }
    tags.retain(|t| !t.1.is_empty());
    out
}

fn tags_add(into: &mut Vec<MTag>, more: Vec<MTag>) {
    for (src, r) in more {
        match into.iter_mut().find(|t| t.0 == src) {
            Some(t) => {
                t.1.extend(r);
                t.1.sort();
                let mut m: Ranges = Vec::new();
                for (a, b) in t.1.drain(..) {
                    match m.last_mut() {
                        Some(l) if a <= l.1 => l.1 = l.1.max(b),
                        _ => m.push((a, b)),
                    }
                }
                t.1 = m;
            }
            None => into.push((src, r)),
        }
    }
}

/// Units issued beyond the stock, open until receipts cover them: the line, the key
/// a transfer took them to, the open quantity, its provisional cost and the open positions.
#[derive(Debug, Clone)]
struct ModelShort {
    owner: Owner,
    target: Option<(usize, usize)>,
    qty: Qty,
    amount: Amount,
    open: Ranges,
}

/// A line of a key that took provisional units:
/// `(source, line, its transfer target, positions, alias)`. With a non-empty `alias`, the units
/// covered the shortage of the line (a transfer) and stand for these provisional positions of its
/// own, rank by rank; with an empty one, the line took the units themselves.
type ModelTaker = (Owner, Owner, Option<(usize, usize)>, Ranges, Ranges);

/// Who holds the positions a correction reaches: a taker (by its index) or a layer tag.
type ModelHolder = (Option<usize>, Option<(usize, usize)>, Ranges);

/// A change of a line's cost: `(line, its transfer target, delta, whose positions, positions,
/// positions not final, the lines that passed it on as their own)`. A transfer passes the
/// correction of those positions on to its target; the holders there keep the positions not yet
/// final for the final correction; a line reached again passes nothing on (a ring).
type ModelCover = (
    Owner,
    Option<(usize, usize)>,
    Amount,
    Owner,
    Ranges,
    Ranges,
    Vec<(Owner, Ranges)>,
);

#[derive(Debug, Clone, Default)]
struct ModelKey {
    /// FIFO layers in the order of arrival at the enterprise (НП(С)БО 9 п. 20: a transferred
    /// layer keeps the arrival of its receipt); one aggregate layer for the average method.
    layers: VecDeque<Part>,
    /// Open shortages in the order they arose.
    shorts: VecDeque<ModelShort>,
    /// The lines of the key that took provisional units ([`ModelTaker`]).
    takers: Vec<ModelTaker>,
    /// An amount without units (a correction that reached a key without goods).
    residue: Amount,
    reference: Option<(Qty, Amount)>,
    /// The line that took the last units (leaving no layers and no shortages) and its transfer
    /// target: while the key has no goods, what a correction leaves at the key goes on to that
    /// line.
    last_out: Option<(Owner, Option<(usize, usize)>)>,
    /// Lines whose shortage a receipt of this document covered in full, and transfers whose
    /// shortage was covered by provisional units of other lines (their chain stays open).
    /// [`simulate`] reads them at the end of the document.
    closed: Vec<Owner>,
    standing: Vec<Owner>,
}

impl ModelKey {
    fn totals(&self) -> (Qty, Amount) {
        let mut q = Qty::ZERO;
        let mut a = self.residue;
        for (_, _, lq, la, _) in &self.layers {
            q += *lq;
            a += *la;
        }
        for s in &self.shorts {
            q -= s.qty;
            a -= s.amount;
        }
        (q, a)
    }

    /// The quantity, amount and provisional units of the layers.
    fn pool(&self) -> (Qty, Amount, Vec<MTag>) {
        let mut tags = Vec::new();
        let (q, a) = self
            .layers
            .iter()
            .fold((Qty::ZERO, Amount::ZERO), |(q, a), l| {
                tags_add(&mut tags, l.4.clone());
                (q + l.2, a + l.3)
            });
        (q, a, tags)
    }

    /// Records that the line `by` took the provisional units `tags` (not units of its own
    /// shortage).
    fn took(&mut self, by: Owner, target: Option<(usize, usize)>, tags: &[MTag]) {
        for (src, r) in tags {
            if *src == by {
                continue;
            }
            // The last line that took units of this source.
            match self.takers.iter_mut().rev().find(|t| t.0 == *src) {
                Some(t) if t.1 == by && t.4.is_empty() => {
                    let mut v = vec![(t.0, t.3.clone())];
                    tags_add(&mut v, vec![(*src, r.clone())]);
                    t.3 = v.remove(0).1;
                }
                _ => self.takers.push((*src, by, target, r.clone(), Vec::new())),
            }
        }
    }

    fn receive(
        &mut self,
        average: bool,
        batch: Option<Id>,
        since: Arrival,
        q: Qty,
        a: Amount,
        tags: Vec<MTag>,
    ) -> Vec<ModelCover> {
        self.reference = Some((q, a));
        if average && self.layers.len() > 1 {
            let (pq, pa, pt) = self.pool();
            self.layers.clear();
            self.layers.push_back((None, None, pq, pa, pt));
        }
        // Provisional units returning to a key whose line took them are no longer with that line.
        for (src, r) in &tags {
            for t in self.takers.iter_mut().filter(|t| t.0 == *src) {
                Self::drop_positions(t, r);
            }
        }
        self.takers.retain(|t| !t.3.is_empty());
        // The receipt covers the open shortages first, at its own price.
        let (mut lq, mut la, mut lt) = (q, a, tags);
        let mut covers = Vec::new();
        while lq.is_positive() && !self.shorts.is_empty() {
            let s = self.shorts[0].clone();
            let take = if s.qty < lq { s.qty } else { lq };
            let actual = Self::part(take, lq, la);
            let provisional = Self::part(take, s.qty, s.amount);
            let got = tags_take(&mut lt, take, lq);
            lq -= take;
            la -= actual;
            // The line's own provisional units come back home: their positions still open cancel
            // out; those an earlier portion already covered are units like any other (`home`).
            let mut open = s.open.clone();
            let mut own = Qty::ZERO;
            let mut home: Vec<MTag> = Vec::new();
            for (src, r) in &got {
                if *src == s.owner {
                    let (still, covered) = r_cut(r, &open);
                    open = r_cut(&open, &still).1;
                    own += r_len(&still);
                    if !covered.is_empty() {
                        home.push((*src, covered));
                    }
                }
            }
            let covered = r_first(&mut open, take - own);
            // Provisional units of other lines that covered a transfer's shortage stand for the
            // provisional units it passed on (the first covered positions for the first source).
            // The transfer holds them, and this correction of those positions is not final.
            let mut keep: Ranges = Vec::new();
            if s.target.is_some() {
                if got.iter().any(|t| t.0 != s.owner) {
                    self.standing.push(s.owner);
                }
                let mut rest = covered.clone();
                let stand: Vec<MTag> = got
                    .iter()
                    .filter(|t| t.0 != s.owner)
                    .cloned()
                    .chain(home)
                    .collect();
                for (src, r) in &stand {
                    let alias = r_first(&mut rest, r_len(r));
                    if alias.is_empty() {
                        continue;
                    }
                    let mut mine = r.clone();
                    let mine = r_first(&mut mine, r_len(&alias));
                    keep.extend(alias.iter().copied());
                    keep = r_norm(keep);
                    self.takers.push((*src, s.owner, s.target, mine, alias));
                }
            } else {
                self.took(s.owner, s.target, &got);
            }
            let head = &mut self.shorts[0];
            head.qty -= take;
            head.amount -= provisional;
            head.open = open;
            covers.push((
                s.owner,
                s.target,
                actual - provisional,
                s.owner,
                covered,
                keep,
                Vec::new(),
            ));
            if head.qty.is_zero() {
                self.shorts.pop_front();
                self.closed.push(s.owner);
            }
            // The whole receipt went to the line's shortage: its units are the last ones gone, and
            // any amount the key kept without units goes on with them.
            if lq.is_zero() {
                self.note_out(s.owner, s.target);
                if self.layers.is_empty() && self.shorts.is_empty() && !self.residue.is_zero() {
                    let r = std::mem::take(&mut self.residue);
                    covers.push((
                        s.owner,
                        s.target,
                        r,
                        s.owner,
                        Vec::new(),
                        Vec::new(),
                        vec![(s.owner, Vec::new())],
                    ));
                }
            }
        }
        if lq.is_positive() {
            la += std::mem::take(&mut self.residue);
            if average {
                let (pq, pa, mut pt) = self.pool();
                tags_add(&mut pt, lt);
                self.layers.clear();
                self.layers.push_back((None, None, pq + lq, pa + la, pt));
            } else {
                // The layer goes after every layer that arrived no later.
                let at = self
                    .layers
                    .iter()
                    .position(|l| l.1 > since)
                    .unwrap_or(self.layers.len());
                self.layers.insert(at, (batch, since, lq, la, lt));
            }
        }
        self.remember(average);
        covers
    }

    /// Drops the provisional positions of the lines in `done` (their shortage was covered in full
    /// at an earlier moment, so no correction of them can come any more): they are units like any
    /// other now, and an issue takes its share of a source's open positions alone.
    fn prune(&mut self, done: &HashSet<Owner>) {
        for l in self.layers.iter_mut() {
            l.4.retain(|t| !done.contains(&t.0));
        }
        self.takers.retain(|t| !done.contains(&t.0));
    }

    /// Removes the positions `r` from a taker (and the positions of its line they stand for).
    fn drop_positions(t: &mut ModelTaker, r: &Ranges) {
        if !t.4.is_empty() {
            let gone = r_map(&t.3, &t.4, &r_cut(&t.3, r).0);
            t.4 = r_cut(&t.4, &gone).1;
        }
        t.3 = r_cut(&t.3, r).1;
    }

    /// Applies the correction `amount` of the positions `q` of `src` that reached the key. It is
    /// split between the lines that took them and the units on hand, by their number; each position
    /// is corrected once, except `keep` (not final yet).
    fn correct(
        &mut self,
        average: bool,
        src: Owner,
        q: &Ranges,
        keep: &Ranges,
        path: &[(Owner, Ranges)],
        amount: Amount,
    ) -> Vec<ModelCover> {
        let mut holders: Vec<ModelHolder> = Vec::new();
        for (i, t) in self.takers.iter().enumerate() {
            if t.0 == src {
                let (inside, _) = r_cut(&t.3, q);
                if !inside.is_empty() {
                    holders.push((Some(i), None, inside));
                }
            }
        }
        for (li, l) in self.layers.iter().enumerate() {
            for (gi, (s2, r)) in l.4.iter().enumerate() {
                if *s2 == src {
                    let (inside, _) = r_cut(r, q);
                    if !inside.is_empty() {
                        holders.push((None, Some((li, gi)), inside));
                    }
                }
            }
        }
        // Counts all the positions of `q`, so the share of those nobody holds stays with the stock.
        let mut left_q: Qty = r_len(q);
        if left_q.is_zero() || holders.is_empty() {
            let out = self.stay(amount, path).into_iter().collect();
            self.remember(average);
            return out;
        }
        let mut left = amount;
        let mut ring = Amount::ZERO;
        let mut out = Vec::new();
        for (taker, layer, r) in &holders {
            let n = r_len(r);
            let part = Self::part(n, left_q, left);
            left -= part;
            left_q -= n;
            if let Some(i) = taker {
                let t = &self.takers[*i];
                if !part.is_zero() {
                    let kept = r_cut(r, keep).0;
                    if t.4.is_empty() {
                        out.push((t.1, t.2, part, src, r.clone(), kept, path.to_vec()));
                    } else {
                        // The units stood for provisional units of the line, so it passes the
                        // correction on as one for those units, except for the ones it has already
                        // passed on (a ring): their share stays with the stock here.
                        let mapped = r_map(&t.3, &t.4, r);
                        let before: Ranges = r_norm(
                            path.iter()
                                .filter(|x| x.0 == t.1)
                                .flat_map(|x| x.1.iter().copied())
                                .collect(),
                        );
                        let onward = r_cut(&mapped, &before).1;
                        let delta = Self::part(r_len(&onward), r_len(&mapped), part);
                        ring += part - delta;
                        if !delta.is_zero() {
                            let mut passed = path.to_vec();
                            passed.push((t.1, onward.clone()));
                            let kept = r_cut(&r_map(&t.3, &t.4, &kept), &onward).0;
                            out.push((t.1, t.2, delta, t.1, onward, kept, passed));
                        }
                    }
                }
            }
            if let Some((li, _)) = layer {
                self.layers[*li].3 += part;
            }
        }
        for (taker, layer, r) in &holders {
            let gone = r_cut(r, keep).1;
            if let Some(i) = taker {
                Self::drop_positions(&mut self.takers[*i], &gone);
            }
            if let Some((li, gi)) = layer {
                self.layers[*li].4[*gi].1 = r_cut(&self.layers[*li].4[*gi].1, &gone).1;
            }
        }
        self.takers.retain(|t| !t.3.is_empty());
        for l in self.layers.iter_mut() {
            l.4.retain(|t| !t.1.is_empty());
        }
        left += ring;
        out.extend(self.stay(left, path));
        self.remember(average);
        out
    }

    /// Places what a correction leaves at the key. While there are goods, the stock takes it.
    /// Without goods, the line that took the last units takes it (a transfer passes it on to its
    /// target), each line only once along the way (marked by an entry without positions in the
    /// path); otherwise it goes to the residue.
    fn stay(&mut self, amount: Amount, path: &[(Owner, Ranges)]) -> Option<ModelCover> {
        if amount.is_zero() {
            return None;
        }
        let empty = self.layers.is_empty() && self.shorts.is_empty();
        match self.last_out {
            Some((line, target))
                if empty && !path.iter().any(|x| x.0 == line && x.1.is_empty()) =>
            {
                let mut passed = path.to_vec();
                passed.push((line, Vec::new()));
                Some((line, target, amount, line, Vec::new(), Vec::new(), passed))
            }
            _ => {
                self.adjust(amount);
                None
            }
        }
    }

    /// After an issue of `owner`: the line that took the last units.
    fn note_out(&mut self, owner: Owner, target: Option<(usize, usize)>) {
        if self.layers.is_empty() && self.shorts.is_empty() {
            self.last_out = Some((owner, target));
        }
    }

    fn remember(&mut self, average: bool) {
        let (tq, ta) = self.totals();
        if average && tq.is_positive() {
            self.reference = Some((tq, ta));
        }
    }

    /// An amount without quantity: to the newest layer, else a residue.
    fn adjust(&mut self, delta: Amount) {
        match self.layers.back_mut() {
            Some(l) => l.3 += delta,
            None => self.residue += delta,
        }
    }

    /// `layer_amount × take / layer_qty` rounded to kopecks; the whole amount for the whole layer.
    fn part(take: Qty, lq: Qty, la: Amount) -> Amount {
        if take == lq {
            la
        } else {
            Amount::new(la.decimal() * take.decimal() / lq.decimal())
        }
    }

    fn issue(
        &mut self,
        average: bool,
        q: Qty,
        owner: Owner,
        target: Option<(usize, usize)>,
    ) -> Vec<Part> {
        if average {
            let (pq, pa, mut pt) = self.pool();
            let (cost, mut tags) = if pq >= q {
                let cost = Self::part(q, pq, pa);
                let got = tags_take(&mut pt, q, pq);
                self.layers.clear();
                if pq > q {
                    self.layers.push_back((None, None, pq - q, pa - cost, pt));
                } else {
                    self.residue += pa - cost;
                }
                (cost, got)
            } else {
                let short = q - pq;
                let provisional = if pq.is_positive() {
                    Self::part(short, pq, pa)
                } else {
                    self.reference
                        .map(|(rq, ra)| Self::part(short, rq, ra))
                        .unwrap_or(Amount::ZERO)
                };
                self.layers.clear();
                self.shorts.push_back(ModelShort {
                    owner,
                    target,
                    qty: short,
                    amount: provisional,
                    open: vec![(Qty::ZERO, short)],
                });
                (pa + provisional, std::mem::take(&mut pt))
            };
            self.took(owner, target, &tags);
            if pq < q {
                tags_add(&mut tags, vec![(owner, vec![(Qty::ZERO, q - pq)])]);
            }
            self.note_out(owner, target);
            let cost = cost + self.hand_over();
            self.remember(average);
            return vec![(None, None, q, cost, tags)];
        }
        let mut out: Vec<Part> = Vec::new();
        let push = |out: &mut Vec<Part>, p: Part| match out.last_mut() {
            Some(last) if last.0 == p.0 && last.1 == p.1 => {
                last.2 += p.2;
                last.3 += p.3;
                tags_add(&mut last.4, p.4);
            }
            _ => out.push(p),
        };
        let mut rest = q;
        while rest.is_positive() && !self.layers.is_empty() {
            let (batch, since, lq, la, mut lt) = self.layers.pop_front().unwrap();
            let take = if rest < lq { rest } else { lq };
            let cost = Self::part(take, lq, la);
            let got = tags_take(&mut lt, take, lq);
            self.took(owner, target, &got);
            push(&mut out, (batch, since, take, cost, got));
            if take < lq {
                self.layers
                    .push_front((batch, since, lq - take, la - cost, lt));
            }
            rest -= take;
        }
        if rest.is_positive() {
            let cost = self
                .reference
                .map(|(rq, ra)| Self::part(rest, rq, ra))
                .unwrap_or(Amount::ZERO);
            self.shorts.push_back(ModelShort {
                owner,
                target,
                qty: rest,
                amount: cost,
                open: vec![(Qty::ZERO, rest)],
            });
            push(
                &mut out,
                (
                    None,
                    None,
                    rest,
                    cost,
                    vec![(owner, vec![(Qty::ZERO, rest)])],
                ),
            );
        }
        self.note_out(owner, target);
        let r = self.hand_over();
        if let Some(last) = out.last_mut() {
            last.3 += r;
        }
        out
    }

    /// Returns the amount without units that an issue takes with it when it takes the last units.
    fn hand_over(&mut self) -> Amount {
        if self.layers.is_empty() && self.shorts.is_empty() {
            std::mem::take(&mut self.residue)
        } else {
            Amount::ZERO
        }
    }
}

/// A correction that reaches a key after the covering document: `(key, whose positions,
/// positions, positions not final, the lines that passed it on as their own, amount)`.
type Later = (
    (usize, usize),
    Owner,
    Ranges,
    Ranges,
    Vec<(Owner, Ranges)>,
    Amount,
);

/// Applies the corrections of the covers: each line's cost changes immediately, and the receiving
/// key of a transfer gets its correction after the covering document (`later`, applied by
/// [`simulate`] at the end of the document).
fn settle(costs: &mut HashMap<Owner, Amount>, later: &mut Vec<Later>, covers: Vec<ModelCover>) {
    for (owner, target, delta, src, r, keep, path) in covers {
        if delta.is_zero() {
            continue;
        }
        *costs.entry(owner).or_insert(Amount::ZERO) += delta;
        if let Some(t) = target {
            later.push((t, src, r, keep, path, delta));
        }
    }
}

#[derive(Debug, Clone)]
enum Line {
    Receipt {
        wh: usize,
        item: usize,
        qty: Qty,
        amount: Amount,
    },
    Issue {
        wh: usize,
        item: usize,
        qty: Qty,
    },
    Transfer {
        from: usize,
        to: usize,
        item: usize,
        qty: Qty,
    },
}

#[derive(Debug, Clone)]
struct Doc {
    id: Id,
    date: NaiveDate,
    seq: i64,
    posted: bool,
    lines: Vec<Line>,
}

struct Expected {
    /// Cost of each costing line `(document, line number)` of posted documents.
    costs: HashMap<(Id, i64), Amount>,
    balances: HashMap<(usize, usize), (Qty, Amount)>,
}

fn simulate(docs: &[Doc], average: bool) -> Expected {
    let mut posted: Vec<&Doc> = docs.iter().filter(|d| d.posted).collect();
    posted.sort_by_key(|d| (d.date, d.seq, d.id));
    let mut keys: HashMap<(usize, usize), ModelKey> = HashMap::new();
    let mut costs: HashMap<Owner, Amount> = HashMap::new();
    // A line's chain of provisional units ends when its shortage is covered in full, unless
    // provisional units of other lines covered it (they stand for its own, and their correction may
    // still come). From the next moment on, its positions are dropped everywhere.
    let mut closed: HashSet<Owner> = HashSet::new();
    let mut standing: HashSet<Owner> = HashSet::new();
    for d in posted {
        let done: HashSet<Owner> = closed.difference(&standing).copied().collect();
        for k in keys.values_mut() {
            k.prune(&done);
        }
        let mut later: Vec<Later> = Vec::new();
        // Receipts of other sources come first within a document.
        for l in &d.lines {
            if let Line::Receipt {
                wh,
                item,
                qty,
                amount,
            } = l
            {
                let covers = keys.entry((*wh, *item)).or_default().receive(
                    average,
                    Some(d.id),
                    Some((d.date, d.seq)),
                    *qty,
                    *amount,
                    Vec::new(),
                );
                settle(&mut costs, &mut later, covers);
            }
        }
        let mut line_no = 0;
        for l in &d.lines {
            match l {
                Line::Receipt { .. } => {}
                Line::Issue { wh, item, qty } => {
                    line_no += 1;
                    let owner = (d.id, line_no);
                    let parts = keys
                        .entry((*wh, *item))
                        .or_default()
                        .issue(average, *qty, owner, None);
                    *costs.entry(owner).or_insert(Amount::ZERO) +=
                        parts.iter().map(|p| p.3).sum::<Amount>();
                }
                Line::Transfer {
                    from,
                    to,
                    item,
                    qty,
                } => {
                    line_no += 1;
                    let owner = (d.id, line_no);
                    let parts = keys.entry((*from, *item)).or_default().issue(
                        average,
                        *qty,
                        owner,
                        Some((*to, *item)),
                    );
                    *costs.entry(owner).or_insert(Amount::ZERO) +=
                        parts.iter().map(|p| p.3).sum::<Amount>();
                    // A shortage portion (no arrival) is received at the transfer moment.
                    for (batch, since, q, a, tags) in parts {
                        let covers = keys.entry((*to, *item)).or_default().receive(
                            average,
                            batch,
                            since.or(Some((d.date, d.seq))),
                            q,
                            a,
                            tags,
                        );
                        settle(&mut costs, &mut later, covers);
                    }
                }
            }
        }
        // A correction on the key that received the units reaches whoever holds them now: the units
        // on hand or the lines that took them. A transfer passes its share further on.
        let mut queue: VecDeque<Later> = later.into();
        while let Some((t, src, r, keep, path, delta)) = queue.pop_front() {
            let covers = keys
                .entry(t)
                .or_default()
                .correct(average, src, &r, &keep, &path, delta);
            let mut more = Vec::new();
            settle(&mut costs, &mut more, covers);
            queue.extend(more);
        }
        for k in keys.values_mut() {
            closed.extend(k.closed.drain(..));
            standing.extend(k.standing.drain(..));
        }
    }
    Expected {
        costs,
        balances: keys.into_iter().map(|(k, s)| (k, s.totals())).collect(),
    }
}

// ---- operations -------------------------------------------------------------------------------

#[derive(Debug, Clone)]
enum Op {
    Receipt {
        day: u64,
        wh: usize,
        item: usize,
        qty: i64,
        cents: i64,
    },
    Sale {
        day: u64,
        wh: usize,
        item: usize,
        qty: i64,
    },
    Transfer {
        day: u64,
        from: usize,
        shift: usize,
        item: usize,
        qty: i64,
    },
    Swap {
        day: u64,
        a: usize,
        shift: usize,
        item: usize,
        qty1: i64,
        qty2: i64,
    },
    Unpost {
        idx: usize,
    },
    Post {
        idx: usize,
    },
    Redate {
        idx: usize,
        day: u64,
    },
    Requantity {
        idx: usize,
        qty: i64,
    },
}

/// Quantities in thousandths: whole units, sometimes with a half.
fn qty_strategy() -> impl Strategy<Value = i64> {
    (1i64..=12, any::<bool>()).prop_map(|(u, half)| u * 1000 + if half { 500 } else { 0 })
}

fn op_strategy() -> impl Strategy<Value = Op> {
    let day = 0u64..110;
    prop_oneof![
        5 => (day.clone(), 0usize..3, 0usize..2, qty_strategy(), 0i64..60_000)
            .prop_map(|(day, wh, item, qty, cents)| Op::Receipt { day, wh, item, qty, cents }),
        4 => (day.clone(), 0usize..3, 0usize..2, qty_strategy())
            .prop_map(|(day, wh, item, qty)| Op::Sale { day, wh, item, qty }),
        3 => (day.clone(), 0usize..3, 1usize..3, 0usize..2, qty_strategy())
            .prop_map(|(day, from, shift, item, qty)| Op::Transfer { day, from, shift, item, qty }),
        1 => (day.clone(), 0usize..3, 1usize..3, 0usize..2, qty_strategy(), qty_strategy())
            .prop_map(|(day, a, shift, item, qty1, qty2)| Op::Swap { day, a, shift, item, qty1, qty2 }),
        2 => any::<usize>().prop_map(|idx| Op::Unpost { idx }),
        1 => any::<usize>().prop_map(|idx| Op::Post { idx }),
        2 => (any::<usize>(), day).prop_map(|(idx, day)| Op::Redate { idx, day }),
        1 => (any::<usize>(), qty_strategy()).prop_map(|(idx, qty)| Op::Requantity { idx, qty }),
    ]
}

struct World {
    f: Fx,
    whs: [Id; 3],
    items: [Id; 2],
    docs: Vec<Doc>,
}

fn day(d: u64) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 1, 1).unwrap() + Days::new(d)
}

fn qty(th: i64) -> Qty {
    Qty::from_scaled(th)
}

impl World {
    fn new(average: bool, allow_negative: bool) -> World {
        let method = if average {
            InventoryMethod::Average
        } else {
            InventoryMethod::Fifo
        };
        let f = fx_with(method, allow_negative);
        let whs = [f.wh1, f.wh2, f.wh3];
        let items = [f.sugar, f.salt];
        World {
            f,
            whs,
            items,
            docs: Vec::new(),
        }
    }

    /// Accepts the result of a call: a shortage rejection (1003) leaves the world unchanged.
    fn accept(r: Result<Value, RpcError>) -> Option<Value> {
        match r {
            Ok(v) => Some(v),
            Err(e) if e.code == 1003 => None,
            Err(e) => panic!("unexpected error [{}] {} {}", e.code, e.message, e.data),
        }
    }

    fn create(
        &mut self,
        doc_type: &str,
        on: NaiveDate,
        header: Value,
        rows: Value,
        lines: Vec<Line>,
    ) {
        let doc = self.f.t.doc_json(
            doc_type,
            self.f.org,
            &on.to_string(),
            header,
            json!({"goods": rows}),
        );
        if let Some(v) = Self::accept(self.f.t.call("doc.save", json!({"doc": doc, "post": true})))
        {
            self.docs.push(Doc {
                id: id_of(&v),
                date: on,
                seq: v["seq"].as_i64().unwrap(),
                posted: true,
                lines,
            });
        }
    }

    fn apply(&mut self, op: &Op) {
        match *op {
            Op::Receipt {
                day: d,
                wh,
                item,
                qty: q,
                cents,
            } => {
                let (qty, amount) = (qty(q), Amount::from_scaled(cents));
                self.create(
                    "test_receipt",
                    day(d),
                    json!({"warehouse": self.whs[wh]}),
                    json!([{"item": self.items[item], "qty": qty, "amount": amount}]),
                    vec![Line::Receipt {
                        wh,
                        item,
                        qty,
                        amount,
                    }],
                );
            }
            Op::Sale {
                day: d,
                wh,
                item,
                qty: q,
            } => {
                let qty = qty(q);
                self.create(
                    "test_sale",
                    day(d),
                    json!({"warehouse": self.whs[wh]}),
                    json!([{"item": self.items[item], "qty": qty}]),
                    vec![Line::Issue { wh, item, qty }],
                );
            }
            Op::Transfer {
                day: d,
                from,
                shift,
                item,
                qty: q,
            } => {
                let to = (from + shift) % 3;
                let qty = qty(q);
                self.create(
                    "inventory.stock_transfer",
                    day(d),
                    json!({"warehouseFrom": self.whs[from], "warehouseTo": self.whs[to]}),
                    json!([{"item": self.items[item], "qty": qty}]),
                    vec![Line::Transfer {
                        from,
                        to,
                        item,
                        qty,
                    }],
                );
            }
            Op::Swap {
                day: d,
                a,
                shift,
                item,
                qty1,
                qty2,
            } => {
                let b = (a + shift) % 3;
                let (q1, q2) = (qty(qty1), qty(qty2));
                self.create(
                    "test_swap",
                    day(d),
                    json!({}),
                    json!([
                        {"from": self.whs[a], "to": self.whs[b], "item": self.items[item], "qty": q1},
                        {"from": self.whs[b], "to": self.whs[a], "item": self.items[item], "qty": q2}
                    ]),
                    vec![
                        Line::Transfer { from: a, to: b, item, qty: q1 },
                        Line::Transfer { from: b, to: a, item, qty: q2 },
                    ],
                );
            }
            Op::Unpost { idx } => {
                let Some(i) = self.pick(idx) else { return };
                // Unposting is rejected (1003) when its receipts covered a later issue.
                if self.docs[i].posted
                    && Self::accept(self.f.t.call("doc.unpost", json!({"id": self.docs[i].id})))
                        .is_some()
                {
                    self.docs[i].posted = false;
                }
            }
            Op::Post { idx } => {
                let Some(i) = self.pick(idx) else { return };
                if !self.docs[i].posted
                    && Self::accept(self.f.t.call("doc.post", json!({"id": self.docs[i].id})))
                        .is_some()
                {
                    self.docs[i].posted = true;
                }
            }
            Op::Redate { idx, day: d } => {
                let Some(i) = self.pick(idx) else { return };
                let on = day(d);
                if self.save_edit(i, |v| v["date"] = json!(on.to_string())) {
                    self.docs[i].date = on;
                }
            }
            Op::Requantity { idx, qty: q } => {
                let Some(i) = self.pick(idx) else { return };
                let new = qty(q);
                if self.save_edit(i, |v| v["tables"]["goods"][0]["qty"] = json!(new)) {
                    match &mut self.docs[i].lines[0] {
                        Line::Receipt { qty, .. }
                        | Line::Issue { qty, .. }
                        | Line::Transfer { qty, .. } => *qty = new,
                    }
                }
            }
        }
    }

    fn pick(&self, idx: usize) -> Option<usize> {
        (!self.docs.is_empty()).then(|| idx % self.docs.len())
    }

    /// Saves an edited document (a posted one is reposted). Returns whether it was accepted.
    fn save_edit(&mut self, i: usize, f: impl FnOnce(&mut Value)) -> bool {
        let mut v = self.f.t.ok("doc.get", json!({"id": self.docs[i].id}));
        f(&mut v);
        let saved = Self::accept(self.f.t.call("doc.save", json!({"doc": v})));
        if let Some(s) = &saved {
            assert_eq!(s["seq"].as_i64().unwrap(), self.docs[i].seq, "seq is kept");
        }
        saved.is_some()
    }

    fn check(&mut self, average: bool) {
        // 1. incremental == full recalculation
        let v = self.f.verify();
        assert_eq!(v["ok"], true, "verifyCosting: {v:#}");
        // 2. incremental == independent model
        let expected = simulate(&self.docs, average);
        for d in &self.docs {
            let costing_lines = d
                .lines
                .iter()
                .filter(|l| !matches!(l, Line::Receipt { .. }))
                .count() as i64;
            for line in 1..=costing_lines {
                let actual = self.f.line_cost(d.id, line);
                let want = if d.posted {
                    expected.costs[&(d.id, line)]
                } else {
                    Amount::ZERO
                };
                assert_eq!(actual, want, "document {:?} line {line}", d);
            }
        }
        for (wh, w) in self.whs.iter().enumerate() {
            for (item, it) in self.items.iter().enumerate() {
                let want = expected
                    .balances
                    .get(&(wh, item))
                    .copied()
                    .unwrap_or_default();
                assert_eq!(
                    self.f.stock(*w, *it, "2026-12-31"),
                    want,
                    "balance of key ({wh}, {item})"
                );
            }
        }
        // 3. Invariants the model does not give: stock without units has no value (L3
        //    `engine.stock_zero_qty_zero_amount`), and value is conserved: what was received is
        //    either in stock or in the cost of what was sold.
        let mut on_hand = Amount::ZERO;
        for w in &self.whs {
            for it in &self.items {
                let (q, a) = self.f.stock(*w, *it, "2026-12-31");
                assert!(
                    !q.is_zero() || a.is_zero(),
                    "a key without units has a value: {a}"
                );
                on_hand += a;
            }
        }
        let (mut received, mut sold) = (Amount::ZERO, Amount::ZERO);
        for d in self.docs.iter().filter(|d| d.posted) {
            let mut line_no = 0;
            for l in &d.lines {
                match l {
                    Line::Receipt { amount, .. } => received += *amount,
                    Line::Issue { .. } => {
                        line_no += 1;
                        sold += self.f.line_cost(d.id, line_no);
                    }
                    Line::Transfer { .. } => line_no += 1,
                }
            }
        }
        assert_eq!(
            sold + on_hand,
            received,
            "the cost sold and the stock against the receipts"
        );
        // 4. a full recalculation finds nothing to change
        let r = self
            .f
            .t
            .ok("inventory.costing.recalculate", json!({"org": self.f.org}));
        assert_eq!(r["changedEntries"], 0, "recalculate: {r}");
    }
}

proptest! {
    // 64 cases by default; `PROPTEST_CASES=1000 cargo test …` for a longer run
    #![proptest_config(ProptestConfig {
        cases: std::env::var("PROPTEST_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(64),
        ..ProptestConfig::default()
    })]

    #[test]
    fn incremental_costing_equals_full_recalculation(
        average in any::<bool>(),
        allow_negative in prop::bool::weighted(0.7),
        ops in prop::collection::vec(op_strategy(), 1..28),
    ) {
        let mut w = World::new(average, allow_negative);
        for op in &ops {
            w.apply(op);
        }
        w.check(average);
    }

    /// The same property under FIFO only: the method of the property above is drawn at random, so
    /// its cases are split between the methods; this one gives all of them to FIFO (layers, batches
    /// by arrival).
    #[test]
    fn incremental_costing_equals_full_recalculation_fifo(
        allow_negative in prop::bool::weighted(0.7),
        ops in prop::collection::vec(op_strategy(), 1..28),
    ) {
        let mut w = World::new(false, allow_negative);
        for op in &ops {
            w.apply(op);
        }
        w.check(false);
    }

    /// The same property under the average method only.
    #[test]
    fn incremental_costing_equals_full_recalculation_average(
        allow_negative in prop::bool::weighted(0.7),
        ops in prop::collection::vec(op_strategy(), 1..28),
    ) {
        let mut w = World::new(true, allow_negative);
        for op in &ops {
            w.apply(op);
        }
        w.check(true);
    }
}

/// A fixed long sequence (deterministic regression for the property above): many back-dated
/// documents across four months with transfers in all directions.
#[test]
fn long_mixed_sequence() {
    for average in [false, true] {
        let mut w = World::new(average, true);
        let mut n: u64 = 7;
        let mut next = || {
            n = n
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            n >> 33
        };
        for step in 0..160u64 {
            let r = next();
            let d = next() % 110;
            let (wh, item, shift) = (
                (next() % 3) as usize,
                (next() % 2) as usize,
                1 + (next() % 2) as usize,
            );
            let q = 1000 * (1 + (next() % 9) as i64) + if next() % 2 == 0 { 500 } else { 0 };
            let op = match r % 10 {
                0..=2 => Op::Receipt {
                    day: d,
                    wh,
                    item,
                    qty: q,
                    cents: (next() % 40_000) as i64,
                },
                3..=4 => Op::Sale {
                    day: d,
                    wh,
                    item,
                    qty: q,
                },
                5..=6 => Op::Transfer {
                    day: d,
                    from: wh,
                    shift,
                    item,
                    qty: q,
                },
                7 => Op::Swap {
                    day: d,
                    a: wh,
                    shift,
                    item,
                    qty1: q,
                    qty2: q / 2,
                },
                8 => Op::Redate {
                    idx: next() as usize,
                    day: d,
                },
                _ => {
                    if step % 2 == 0 {
                        Op::Unpost {
                            idx: next() as usize,
                        }
                    } else {
                        Op::Post {
                            idx: next() as usize,
                        }
                    }
                }
            };
            w.apply(&op);
        }
        w.check(average);
    }
}

/// A shrunk failure from the property test: units a transfer took beyond the stock come back in the
/// same document and cover a sale and the transfer itself, so the correction reaches the sale
/// through the transfer back. A change of the provisional positions alone must rewrite the rows too
/// (`MovRow::chain`).
#[test]
fn provisional_units_back_in_the_same_document() {
    let mut w = World::new(true, true);
    let r = |day, qty, cents| Op::Receipt {
        day,
        wh: 0,
        item: 0,
        qty,
        cents,
    };
    let ops = vec![
        r(0, 1000, 53),
        Op::Unpost { idx: 0 },
        Op::Swap {
            day: 17,
            a: 2,
            shift: 1,
            item: 0,
            qty1: 2000,
            qty2: 6000,
        },
        r(0, 4000, 4998),
        r(0, 1000, 63),
        r(0, 1000, 0),
        r(0, 1000, 933),
        r(0, 1000, 0),
        r(0, 1000, 0),
        r(0, 1000, 0),
        r(0, 1000, 0),
        Op::Sale {
            day: 0,
            wh: 2,
            item: 0,
            qty: 1000,
        },
    ];
    for op in &ops {
        w.apply(op);
    }
    w.check(true);
}

/// A ring of provisional units: Б → В takes beyond the stock of Б; А → Б, beyond the stock of А,
/// covers it; В → А brings the units of Б → В to А and covers the shortage of А → Б. Each transfer
/// holds the units of the one before it. Here the costs pass on whole and the cover that closes the
/// ring corrects nothing. The property test found rings whose correction is not zero (the rounding
/// of the average); unless the issues that passed it on are remembered (`CoverUnits::path`), they
/// go round without end. This case keeps the shape of the ring.
#[test]
fn a_ring_of_provisional_units_settles() {
    for average in [false, true] {
        let mut w = World::new(average, true);
        let ops = vec![
            Op::Receipt {
                day: 0,
                wh: 0,
                item: 0,
                qty: 1000,
                cents: 300,
            },
            Op::Sale {
                day: 0,
                wh: 0,
                item: 0,
                qty: 1000,
            },
            Op::Receipt {
                day: 0,
                wh: 1,
                item: 0,
                qty: 1000,
                cents: 280,
            },
            Op::Sale {
                day: 0,
                wh: 1,
                item: 0,
                qty: 1000,
            },
            Op::Transfer {
                day: 1,
                from: 1,
                shift: 1,
                item: 0,
                qty: 2000,
            },
            Op::Transfer {
                day: 2,
                from: 0,
                shift: 1,
                item: 0,
                qty: 2000,
            },
            Op::Transfer {
                day: 3,
                from: 2,
                shift: 1,
                item: 0,
                qty: 2000,
            },
            Op::Receipt {
                day: 4,
                wh: 0,
                item: 0,
                qty: 3000,
                cents: 330,
            },
            Op::Sale {
                day: 5,
                wh: 0,
                item: 0,
                qty: 1000,
            },
        ];
        for op in &ops {
            w.apply(op);
        }
        w.check(average);
    }
}

/// Found by the property test (400 cases, the invariant «no value without units»): a transfer both
/// ways inside one document, with the one out of the key going beyond its stock; its own
/// provisional units come back in the last portion, after the earlier portions covered their
/// positions. Taking them for cancelled would leave the last positions uncovered, and the
/// correction that follows the units home (0,46) would stay on the key without units.
#[test]
fn a_swap_beyond_the_stock_leaves_no_value_without_units() {
    let mut w = World::new(false, true);
    let ops = vec![
        Op::Receipt {
            day: 12,
            wh: 1,
            item: 0,
            qty: 10000,
            cents: 14083,
        },
        Op::Transfer {
            day: 45,
            from: 0,
            shift: 2,
            item: 0,
            qty: 10000,
        },
        Op::Transfer {
            day: 79,
            from: 0,
            shift: 2,
            item: 0,
            qty: 6000,
        },
        Op::Receipt {
            day: 3,
            wh: 2,
            item: 0,
            qty: 7500,
            cents: 12629,
        },
        Op::Sale {
            day: 17,
            wh: 1,
            item: 0,
            qty: 2500,
        },
        Op::Swap {
            day: 95,
            a: 0,
            shift: 1,
            item: 0,
            qty1: 12000,
            qty2: 10000,
        },
        Op::Receipt {
            day: 38,
            wh: 0,
            item: 0,
            qty: 7000,
            cents: 9210,
        },
        Op::Receipt {
            day: 9,
            wh: 0,
            item: 0,
            qty: 11000,
            cents: 56352,
        },
    ];
    for op in &ops {
        w.apply(op);
    }
    w.check(false);
}

/// Found by the property test (400 cases): T0 takes units beyond the stock of wh2 to wh1; a month
/// later a transfer both ways sends them on to wh2 (beyond the stock of wh1) and some back, so the
/// units of each transfer cover the shortage of the other. If the end of each chain waits for the
/// end of the other's, the keys recalculate each other without end.
#[test]
fn transfers_whose_units_cover_each_other_settle() {
    let mut w = World::new(true, true);
    let ops = vec![
        Op::Swap {
            day: 36,
            a: 1,
            shift: 1,
            item: 1,
            qty1: 7000,
            qty2: 1500,
        },
        Op::Transfer {
            day: 0,
            from: 2,
            shift: 2,
            item: 1,
            qty: 5500,
        },
    ];
    for op in &ops {
        w.apply(op);
    }
    w.check(true);
}

/// Found by the property test (400 cases, the average): T1 and T2 take 4 and 2 beyond the stock of
/// wh0 to wh2 (it has 1 kg at 0,52), and a transfer both ways in one document sends 4 more beyond
/// the stock and 9 back. The units coming back cover the shortages of T1, T2 and the swap itself,
/// and the corrections go round wh0 ↔ wh2 at one moment. The amounts settle, but if the corrections
/// of one depth were replayed in the order of their stored rows, every rewrite of a line would move
/// its corrections to the end on the other key, which would then write its own in another order,
/// and the two keys would rewrite each other without end (`Event::sort_key`).
#[test]
fn corrections_going_round_two_keys_settle() {
    let mut w = World::new(true, true);
    let t = |qty| Op::Transfer {
        day: 0,
        from: 0,
        shift: 2,
        item: 1,
        qty,
    };
    let ops = vec![
        t(4000),
        Op::Receipt {
            day: 0,
            wh: 2,
            item: 1,
            qty: 1000,
            cents: 52,
        },
        t(2000),
        Op::Swap {
            day: 0,
            a: 0,
            shift: 2,
            item: 1,
            qty1: 4000,
            qty2: 9000,
        },
    ];
    for op in &ops {
        w.apply(op);
    }
    w.check(true);
}

/// Found by the property test (400 cases, the average): a transfer both ways in one document, wh1 →
/// wh2 1 and wh2 → wh1 6,5, both beyond the stock; on day 20 wh1 receives 5 × 0,03; on day 22 wh1 →
/// wh2 10,5 takes everything. The corrections at the moment of that transfer reach wh1 after it is
/// empty. Left on its stock, the share of a ring (swap line 2 at [ 0; 0,443) stands at wh1 for line
/// 1 at [ 0,154; 0,597), which stands at wh2 for line 2 again) would give wh1 0 kg / 0,01 and wh2 5
/// kg / 0,02 (L3 `engine.stock_zero_qty_zero_amount`). Instead, what a correction leaves at a key
/// without goods goes on with the issue that took its last units, here the transfer of day 22 to
/// wh2: 0 / 0,00 and 5 / 0,03 (`CostState::last_out`).
#[test]
fn a_ring_share_does_not_stay_on_a_key_without_units() {
    let mut w = World::new(true, true);
    let ops = vec![
        Op::Transfer {
            day: 22,
            from: 1,
            shift: 1,
            item: 1,
            qty: 10500,
        },
        Op::Receipt {
            day: 20,
            wh: 1,
            item: 1,
            qty: 5000,
            cents: 3,
        },
        Op::Swap {
            day: 0,
            a: 1,
            shift: 1,
            item: 1,
            qty1: 1000,
            qty2: 6500,
        },
    ];
    for op in &ops {
        w.apply(op);
    }
    w.check(true);
}

/// Found by the property test (400 cases, FIFO): a correction reaches wh2 while it is short (no
/// layers, open shortages), so the stock takes it as an amount without units (`residue`). A later
/// receipt goes whole to the shortages; if the residue only joined a layer that a receipt leaves,
/// wh2 would be left with 0 kg and 0,01. So an issue that takes the last units takes it with them,
/// and a receipt spent whole on a shortage passes it on as a correction of that issue
/// (`CostState::hand_over_residue`, `residue_cover`).
#[test]
fn a_residue_leaves_with_the_last_units() {
    let mut w = World::new(false, true);
    let ops = vec![
        Op::Receipt {
            day: 0,
            wh: 0,
            item: 0,
            qty: 1000,
            cents: 0,
        },
        Op::Sale {
            day: 55,
            wh: 2,
            item: 1,
            qty: 1000,
        },
        Op::Receipt {
            day: 59,
            wh: 1,
            item: 1,
            qty: 4500,
            cents: 5,
        },
        Op::Swap {
            day: 0,
            a: 0,
            shift: 2,
            item: 1,
            qty1: 4000,
            qty2: 5000,
        },
        Op::Requantity {
            idx: 10072183748763648953,
            qty: 5000,
        },
        Op::Receipt {
            day: 55,
            wh: 0,
            item: 0,
            qty: 1000,
            cents: 0,
        },
        Op::Sale {
            day: 0,
            wh: 2,
            item: 1,
            qty: 12000,
        },
        Op::Receipt {
            day: 103,
            wh: 2,
            item: 1,
            qty: 7000,
            cents: 0,
        },
        Op::Swap {
            day: 0,
            a: 0,
            shift: 2,
            item: 1,
            qty1: 4500,
            qty2: 5500,
        },
        Op::Receipt {
            day: 0,
            wh: 2,
            item: 1,
            qty: 4000,
            cents: 0,
        },
        Op::Swap {
            day: 59,
            a: 1,
            shift: 2,
            item: 1,
            qty1: 1000,
            qty2: 1000,
        },
        Op::Receipt {
            day: 0,
            wh: 2,
            item: 1,
            qty: 7000,
            cents: 0,
        },
        Op::Swap {
            day: 6,
            a: 1,
            shift: 1,
            item: 1,
            qty1: 7000,
            qty2: 6000,
        },
        Op::Sale {
            day: 0,
            wh: 1,
            item: 1,
            qty: 8000,
        },
    ];
    for op in &ops {
        w.apply(op);
    }
    w.check(false);
}

/// From the average-only property test (400 cases). Once a line's shortage is covered in full (day
/// 0), no correction of its provisional positions can come any more, so the code (`Tag::until`,
/// `CostState::prune`) and the reference model drop them. Kept, they would stand on day 10 for
/// positions of another transfer, those would stay with wh0 as not final, and an issue from the
/// average pool would take its share of dead positions along with the open ones. Goods 0 of the
/// shrunk case are noise and are left out.
///
/// By hand (НП(С)БО 9 п. 16, 17 — the average at the moment of the issue; a shortage at the
/// average, corrected when a receipt covers it):
/// - day 0: wh1 1 at 0,01; wh1 → wh0 11,5 = 0,01 + 10,5 short at 0,01 → 0,105 → 0,12; wh0 → wh1 11
///   = 0,12 × 11 / 11,5 → 0,11, it covers the 10,5 at 0,11 (no correction): wh0 0,5 / 0,01, wh1 0,5
///   / 0,00;
/// - day 10: wh2 → wh0 8, nothing on hand, no price — 0,00, 8 short; wh0 → wh2 5 = 0,01 × 5 / 8,5 →
///   0,01, it covers 5 of the 8: +0,01 to the first transfer, on to wh0 (3,5 / 0,01);
/// - day 12: wh0 → wh1 1,5 = 0,01 × 1,5 / 3,5 → 0,00; wh1 → wh0 1 — 0,00; the receipt at wh2, 1 at
///   0,04, covers 1 of the 3 units still short: +0,04 to that transfer, on to wh0. Of its 3
///   provisional units in the pool of wh0 (3,5) the first line took 1,286 and the second brought
///   0,643 back: the covered unit is 0,643 at wh0 and 0,357 with the first line (at wh1) — 0,04 ×
///   0,357 → 0,01 to the line and on to wh1, 0,03 to wh0 (an even share over the 3 units gives the
///   same: 0,04 × 0,643 / 3 → 0,01).
/// - stock: wh0 3 / 0,04, wh1 1 / 0,01, wh2 −2 / 0,00 (0,05 received).
#[test]
fn swaps_beyond_the_stock_under_the_average_method() {
    let mut w = World::new(true, true);
    let ops = vec![
        Op::Swap {
            day: 12,
            a: 0,
            shift: 1,
            item: 1,
            qty1: 1500,
            qty2: 1000,
        },
        Op::Receipt {
            day: 12,
            wh: 2,
            item: 1,
            qty: 1000,
            cents: 4,
        },
        Op::Receipt {
            day: 0,
            wh: 1,
            item: 1,
            qty: 1000,
            cents: 1,
        },
        Op::Swap {
            day: 10,
            a: 2,
            shift: 1,
            item: 1,
            qty1: 8000,
            qty2: 5000,
        },
        Op::Swap {
            day: 0,
            a: 1,
            shift: 2,
            item: 1,
            qty1: 11500,
            qty2: 11000,
        },
    ];
    for op in &ops {
        w.apply(op);
    }
    w.check(true);
    let f = &w.f;
    let (swap12, swap10) = (w.docs[0].id, w.docs[3].id);
    assert_eq!(f.line_cost(swap12, 1), Amount::from_scaled(1));
    assert_eq!(f.line_cost(swap12, 2), Amount::ZERO);
    assert_eq!(f.line_cost(swap10, 1), Amount::from_scaled(5));
    assert_eq!(
        f.stock(f.wh1, f.salt, "2026-12-31"),
        (qty(3000), Amount::from_scaled(4))
    );
    assert_eq!(
        f.stock(f.wh2, f.salt, "2026-12-31"),
        (qty(1000), Amount::from_scaled(1))
    );
    assert_eq!(
        f.stock(f.wh3, f.salt, "2026-12-31"),
        (qty(-2000), Amount::ZERO)
    );
}
