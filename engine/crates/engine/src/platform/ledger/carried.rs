//! The sides of the ledger as a closing step reads them and writes them back (rules П1–П6).
//!
//! A closing step that rewrites 23, 24, 91, 9x or class 8 reads the balance rows of an account **by
//! side** (the three slots of the account, the cost object (`*_carrier`) and the set of dimensions
//! (`*_dims`)) and credits each row as it was read ([`GlEntry::cr_carried`]). So a step loses no
//! cost analytics, and at the end of the month the analytical account equals the synthetic one on
//! every row (Закон № 996-XIV ст. 9 ч. 3; Інструкція № 291, рах. 23, 91: «аналітичний облік
//! ведеться за … статтями витрат», «за місцями виникнення»).
//!
//! **П1: the amount first, the rows after.** A step computes its amount by the key of the cost
//! object ([`crate::ports::cost_object_key`]) without seeing the sets, and only then
//! [`split_by_rows`] divides it between the balance rows of the key in proportion to their balances
//! (the largest remainder). The parts add up to the amount to the kopeck, and the amount cannot
//! depend on a dimension of management accounting, because the set is an opaque key
//! ([`CarriedDims`]). The only reader of its pairs is [`CarriedDims::regulated`], which refuses a
//! type without the mark «регламентований».
//!
//! **No extra work without analytics.** The balance by side is the balance by the slots of the
//! folds ([`ReadCtx::account_balance`]). Only if the member `BY_ANALYTICS` of the folds has a row
//! of the account with a cost object or a set are the entries of such sides read and moved out of
//! their plain rows.

use std::collections::BTreeMap;
use std::ops::AddAssign;

use kernel::{Amount, CurAmount, Id, MomentBound};

use super::gl::{AccountQuery, GlEntry, codes_under, source_conds};
use super::registers::SqlParams;
use crate::ctx::ReadCtx;
use crate::error::{Error, Result};
use crate::platform::analytics::{AnalyticTypeCode, DimSetKey};
use crate::platform::sql;

/// What the key of a cost object reads of a side ([`crate::ports::cost_object_key`]): its slots
/// and its cost object, never its set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SideRead<'a> {
    pub sub: &'a [Option<String>; 3],
    pub carrier: Option<&'a Id>,
}

impl<'a> SideRead<'a> {
    /// A side of the slots alone (a document line, an account without the ceiling Р).
    pub fn slots(sub: &'a [Option<String>; 3]) -> Self {
        SideRead { sub, carrier: None }
    }
}

/// The set of dimensions of a side, which a closing step carries as an opaque key: the step copies
/// it from the side it credits to the side it debits and never reads it, except for the value of a
/// regulated type ([`CarriedDims::regulated`]; none is declared today).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CarriedDims(Option<DimSetKey>);

impl CarriedDims {
    /// No set.
    pub const NONE: CarriedDims = CarriedDims(None);

    /// Whether the side has no set.
    pub fn is_empty(&self) -> bool {
        self.0.is_none()
    }

    /// The value of the type `code` in the set, only for a type with the mark «регламентований».
    /// The closing never reads a dimension of the user or of an over-ledger module, so a type
    /// without the mark is a program error.
    pub fn regulated(&self, ctx: &ReadCtx<'_>, code: &AnalyticTypeCode) -> Result<Option<Id>> {
        if !crate::platform::analytics::regulated::is_regulated(ctx, code) {
            return Err(Error::internal(format!(
                "закриття читає з набору вимірів лише регламентовані види аналітики, а «{}» — не регламентований",
                code.as_str()
            )));
        }
        let Some(key) = self.0 else {
            return Ok(None);
        };
        Ok(
            crate::platform::analytics::dim_set::pairs_of(ctx.conn(), &key)?
                .get(code.as_str())
                .copied(),
        )
    }

    pub(crate) fn key(&self) -> Option<DimSetKey> {
        self.0
    }

    pub(crate) fn of(key: Option<DimSetKey>) -> Self {
        CarriedDims(key)
    }
}

/// A side as read: the slots of the account, the cost object and the set. A step writes it back
/// with [`GlEntry::dr_carried`] / [`GlEntry::cr_carried`]: on the account it credits, or on the
/// account it debits, with that account's slots ([`CarriedSide::with_sub`]).
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CarriedSide {
    pub sub: [Option<String>; 3],
    pub carrier: Option<Id>,
    dims: CarriedDims,
}

impl CarriedSide {
    /// A side with slots only: no cost object, no set.
    pub fn plain(sub: [Option<String>; 3]) -> Self {
        CarriedSide {
            sub,
            carrier: None,
            dims: CarriedDims::NONE,
        }
    }

    pub(crate) fn new(sub: [Option<String>; 3], carrier: Option<Id>, dims: CarriedDims) -> Self {
        CarriedSide { sub, carrier, dims }
    }

    /// What the key of a cost object reads of it.
    pub fn read(&self) -> SideRead<'_> {
        SideRead {
            sub: &self.sub,
            carrier: self.carrier.as_ref(),
        }
    }

    /// The set of the side.
    pub fn dims(&self) -> CarriedDims {
        self.dims
    }

    /// The same cost object and set with other slots: the side a step debits (Дт 903
    /// [the item of the object] for a row of 23 [item of expenses, division, item]). П3: «той самий
    /// об'єкт витрат; набір рядка як є».
    pub fn with_sub(&self, sub: [Option<String>; 3]) -> Self {
        CarriedSide {
            sub,
            carrier: self.carrier,
            dims: self.dims,
        }
    }

    /// The side without its cost object (an account the cost object does not reach: 901 of the
    /// fixed overheads not allocated).
    pub fn without_carrier(&self) -> Self {
        CarriedSide {
            sub: self.sub.clone(),
            carrier: None,
            dims: self.dims,
        }
    }

    /// The side without its slots (an account whose slots the step sets itself).
    pub fn without_sub(&self) -> Self {
        self.with_sub(Default::default())
    }

    /// The regulated row of the side (П1, [`split_regulated`]): its slots and cost object without
    /// the set, that is, the row the same books would have without the types of R.
    pub fn regulated(&self) -> Self {
        CarriedSide::new(self.sub.clone(), self.carrier, CarriedDims::NONE)
    }
}

/// A balance row of an account by side ([`ReadCtx::account_balance_by_side`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SideBalanceRow {
    /// The leaf account.
    pub account: String,
    pub side: CarriedSide,
    /// The net balance (debit − credit).
    pub net: Amount,
}

impl GlEntry {
    /// П2/П3: sets the debit to the side `s` as read: its slots, cost object and set.
    pub fn dr_carried(mut self, s: &CarriedSide) -> Self {
        self.dr_sub = s.sub.clone();
        self.dr_carrier = s.carrier;
        self.dr_dims = s.dims.key();
        self
    }

    /// П2: the credit is the side `s` as it was read.
    pub fn cr_carried(mut self, s: &CarriedSide) -> Self {
        self.cr_sub = s.sub.clone();
        self.cr_carrier = s.carrier;
        self.cr_dims = s.dims.key();
        self
    }

    /// П3: a debit whose cost object the step chooses itself (the distribution of the overhead,
    /// step 40). It gets the cost object `object` and the dimensions derived from it: the write
    /// path ([`crate::platform::ledger::sides`]) adds the types with `derived_from_cost_object`
    /// that are allowed on the debit account, with their values from `analytics_derived` at the
    /// date of the entry. The set of the side the amount came from is not carried (a label of the
    /// source says nothing about the receiver). An object without a record at the date gives no
    /// value; none is invented.
    pub fn dr_cost_object(mut self, object: crate::typed::AnyItemRef) -> Self {
        self.dr_carrier = Some(object.id());
        self.dr_dims = None;
        self.hints.dr_derived = true;
        self
    }
}

/// П1: **the one split of an amount between rows that carry the values of R: the regulated rows
/// first, the sets after.** `rows` holds `(row, its regulated row, weight)`; `groups` holds the
/// regulated rows with their weights, as the same books without the types of R have them (the
/// summed weights of their rows, see [`split_regulated`]; a caller whose regulated weight is not
/// the total weight of the rows it splits passes its own). `outer` splits `amount` between the
/// groups and `inner` splits the share of each group between its rows, so the amounts by regulated
/// row match those of the books without the types of R to the kopeck; the largest remainder over
/// all the finer rows at once could move a kopeck between the accounts, the divisions or the items
/// of expenses. Every split in «Облік» over rows that may carry the values of R goes through it or
/// through [`allocate_table_regulated`]: the balance rows of a closing step ([`split_by_rows`]),
/// the places of the wages, of their ESV, of the ESV surcharge of «Дія Сіті» and of the vacation
/// reserve («Зарплата»). The parts come in the order of `rows`, one per row (zero ones too). A row
/// of no group, or a group without rows whose share is not zero, is a caller error.
pub fn split_regulated_by<K, R: PartialEq, W, A, V: Default + PartialEq>(
    amount: A,
    groups: Vec<(R, W)>,
    rows: Vec<(K, R, W)>,
    outer: impl FnOnce(A, &[W]) -> Result<Vec<V>>,
    mut inner: impl FnMut(V, &[W]) -> Result<Vec<V>>,
) -> Result<Vec<(K, V)>> {
    let mut members: Vec<Vec<(usize, W)>> = groups.iter().map(|_| Vec::new()).collect();
    let mut keys: Vec<K> = Vec::with_capacity(rows.len());
    for (i, (key, regulated, weight)) in rows.into_iter().enumerate() {
        let g = groups
            .iter()
            .position(|(r, _)| *r == regulated)
            .ok_or_else(|| Error::internal("поділ П1: рядок без свого регламентованого рядка"))?;
        members[g].push((i, weight));
        keys.push(key);
    }
    let weights: Vec<W> = groups.into_iter().map(|(_, w)| w).collect();
    let shares = outer(amount, &weights)?;
    if shares.len() != weights.len() {
        return Err(Error::internal(
            "поділ П1: часток не стільки, скільки регламентованих рядків",
        ));
    }
    let mut parts: Vec<Option<V>> = keys.iter().map(|_| None).collect();
    for (of_group, share) in members.into_iter().zip(shares) {
        if of_group.is_empty() {
            if share != V::default() {
                return Err(Error::internal(
                    "поділ П1: частка регламентованого рядка без рядків",
                ));
            }
            continue;
        }
        let (at, weights): (Vec<usize>, Vec<W>) = of_group.into_iter().unzip();
        let split = inner(share, &weights)?;
        if split.len() != at.len() {
            return Err(Error::internal(
                "поділ П1: часток не стільки, скільки рядків регламентованого рядка",
            ));
        }
        for (i, part) in at.into_iter().zip(split) {
            parts[i] = Some(part);
        }
    }
    Ok(keys
        .into_iter()
        .zip(parts)
        // saturate: every row is a member of a group, so each part is set above
        .map(|(k, p)| (k, p.unwrap_or_default()))
        .collect())
}

/// The regulated rows of `rows` `(row, regulated row, weight)`, each with the summed weight of its
/// rows, in the order of their first row. These are the weights of the books without the types of R
/// when the rows of one regulated row add up to it.
pub fn regulated_groups<K, R: PartialEq + Clone, W: Copy + AddAssign>(
    rows: &[(K, R, W)],
) -> Vec<(R, W)> {
    let mut groups: Vec<(R, W)> = Vec::new();
    for (_, regulated, weight) in rows {
        match groups.iter_mut().find(|(r, _)| r == regulated) {
            Some((_, sum)) => *sum += *weight,
            None => groups.push((regulated.clone(), *weight)),
        }
    }
    groups
}

/// [`split_regulated_by`] with the weights of a regulated row the sums of its rows
/// ([`regulated_groups`]) and one rule `level` on both levels.
pub fn split_regulated<K, R: PartialEq + Clone, W: Copy + AddAssign>(
    amount: Amount,
    rows: Vec<(K, R, W)>,
    level: impl Fn(Amount, &[W]) -> Result<Vec<Amount>>,
) -> Result<Vec<(K, Amount)>> {
    let groups = regulated_groups(&rows);
    split_regulated_by(amount, groups, rows, &level, &level)
}

/// П1 for a table ([`Amount::allocate_table`]: `parts` are the shares of the receivers, `rows` are
/// `(regulated row, balance)` of the rows they credit, each exactly to its balance). The table is
/// built over the regulated rows first (their balances summed, in the order of their first row),
/// then the column of each regulated row (what every receiver takes of it) is split over its own
/// rows. So what a receiver takes of a regulated row is, to the kopeck, what it takes in the books
/// without the types of R (step 40, the overhead of an item over its balance rows of 91).
/// `cells[i][j]` is what part `i` takes of row `j`.
pub fn allocate_table_regulated<R: PartialEq + Clone>(
    parts: &[Amount],
    rows: &[(R, Amount)],
) -> Result<Vec<Vec<Amount>>> {
    let keyed: Vec<(usize, R, Amount)> = rows
        .iter()
        .enumerate()
        .map(|(j, (r, a))| (j, r.clone(), *a))
        .collect();
    let groups = regulated_groups(&keyed);
    let nets: Vec<Amount> = groups.iter().map(|(_, a)| *a).collect();
    let table = |parts: &[Amount], rows: &[Amount]| {
        Amount::allocate_table(parts, rows).map_err(|e| Error::internal(e.to_string()))
    };
    let outer = table(parts, &nets)?;
    let mut cells = vec![vec![Amount::ZERO; rows.len()]; parts.len()];
    for (g, (regulated, _)) in groups.iter().enumerate() {
        let at: Vec<usize> = keyed
            .iter()
            .filter(|(_, r, _)| r == regulated)
            .map(|(j, _, _)| *j)
            .collect();
        let column: Vec<Amount> = outer.iter().map(|by_row| by_row[g]).collect();
        let balances: Vec<Amount> = at.iter().map(|&j| rows[j].1).collect();
        for (i, by_row) in table(&column, &balances)?.into_iter().enumerate() {
            for (&j, cell) in at.iter().zip(by_row) {
                cells[i][j] = cell;
            }
        }
    }
    Ok(cells)
}

/// П1: splits `amount`, the regulated amount of a key, between the balance rows of the key; Σ parts
/// = `amount` to the kopeck. **The regulated rows first, the sets after** ([`split_regulated`]):
/// the amount is split between the regulated rows of the key (the slots and the cost object, that
/// is, the rows the same books would have without the sets), and each part between the rows of its
/// sets. So the amounts by account, analytics of the account and cost object match those of the
/// books without the sets to the kopeck (the largest remainder over finer rows would move a kopeck
/// between the items of expenses). The sign rule applies on both levels: a row with a negative
/// balance is first brought to zero on its own, the rest goes between the rows with a positive
/// balance in proportion to their balances, the kopecks by the largest remainder
/// (`Amount::allocate_by`). When no row has a positive balance (a storno of an earlier write-off),
/// the rows given are the weights as they are (the caller passes what each row had written off).
/// Rows with a zero part are left out; the parts come in the order of `rows`. An amount with no row
/// to take it is an error of the step.
pub fn split_by_rows(
    amount: Amount,
    rows: &[(CarriedSide, Amount)],
) -> Result<Vec<(CarriedSide, Amount)>> {
    if amount.is_zero() {
        return Ok(Vec::new());
    }
    let keyed: Vec<(usize, CarriedSide, Amount)> = rows
        .iter()
        .enumerate()
        .map(|(j, (s, a))| (j, s.regulated(), *a))
        .collect();
    let mut parts: BTreeMap<CarriedSide, Amount> = BTreeMap::new();
    for (j, p) in split_regulated(amount, keyed, split_signed)? {
        *parts.entry(rows[j].0.clone()).or_default() += p;
    }
    let mut out = Vec::new();
    for (side, _) in rows {
        if let Some(p) = parts.remove(side)
            && !p.is_zero()
        {
            out.push((side.clone(), p));
        }
    }
    Ok(out)
}

/// One level of [`split_by_rows`] over the balances `rows`: the rows with a negative balance are
/// brought to zero, and the rest goes between the rows with a positive balance by their balances;
/// without a positive row, by the absolute values of the rows given. The parts are in the order of
/// `rows`.
fn split_signed(amount: Amount, rows: &[Amount]) -> Result<Vec<Amount>> {
    let mut out = vec![Amount::ZERO; rows.len()];
    if amount.is_zero() {
        return Ok(out);
    }
    let mut rest = amount;
    let takers: Vec<usize> = if rows.iter().any(|a| a.is_positive()) {
        for (i, a) in rows.iter().enumerate().filter(|(_, a)| a.is_negative()) {
            out[i] = *a;
            rest -= *a;
        }
        (0..rows.len()).filter(|&i| rows[i].is_positive()).collect()
    } else {
        (0..rows.len()).filter(|&i| !rows[i].is_zero()).collect()
    };
    if rest.is_zero() {
        return Ok(out);
    }
    if takers.is_empty() {
        return Err(Error::internal(format!(
            "немає рядків сальдо, між якими поділити {amount}"
        )));
    }
    let weights: Vec<CurAmount> = takers
        .iter()
        .map(|&i| CurAmount::uah(rows[i].abs()))
        .collect();
    let parts = Amount::allocate_by(rest, &weights).map_err(|e| Error::internal(e.to_string()))?;
    for (i, p) in takers.into_iter().zip(parts) {
        out[i] = p;
    }
    Ok(out)
}

impl ReadCtx<'_> {
    /// The balance rows by side of the leaf accounts under `q.account` at `at` (see the module
    /// doc): the slots, cost object and set of each row; rows with a zero net are left out. The
    /// rows are grouped by the full side (the narrowing of `q` by slots and sources applies).
    pub fn account_balance_by_side(
        &self,
        org: &Id,
        q: &AccountQuery,
        at: MomentBound,
    ) -> Result<Vec<SideBalanceRow>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read = crate::platform::verdict::capture::method(
            self.capture_key(),
            "account_balance_by_side",
        );
        let chart = self.chart()?;
        let q = AccountQuery {
            group_by_subconto: 3,
            by_currency: false,
            ..q.clone()
        };
        let mut out: BTreeMap<(String, CarriedSide), i64> = BTreeMap::new();
        for r in self.account_balance(org, &q, at)? {
            *out.entry((r.account.clone(), CarriedSide::plain(r.sub.clone())))
                .or_default() += r.net().to_scaled();
        }
        let codes = codes_under(&chart, &q.account)?;
        if !codes.is_empty() && self.has_carried_sides(org, &codes)? {
            for (side, sign) in [("dr", 1i64), ("cr", -1i64)] {
                let mut p = SqlParams::new();
                let o = p.push(*org);
                let list = p.push_list(codes.iter().cloned());
                let mut conds = vec![
                    format!("org_id = {o}"),
                    format!("{side}_account IN {list}"),
                    format!("({side}_carrier IS NOT NULL OR {side}_dims IS NOT NULL)"),
                    p.included(at, ""),
                ];
                for (i, f) in q.sub_filter.iter().enumerate() {
                    if let Some(v) = f {
                        let ph = p.push(v.clone());
                        conds.push(format!("{side}_sub{} = {ph}", sql::int(i + 1)));
                    }
                }
                source_conds(&mut p, &mut conds, &q.sources, &q.exclude_sources);
                let text = format!(
                    "SELECT {side}_account, {side}_sub1, {side}_sub2, {side}_sub3, {side}_carrier,
                            {side}_dims, SUM(amount)
                       FROM led_core_gl_entries WHERE {}
                      GROUP BY {side}_account, {side}_sub1, {side}_sub2, {side}_sub3,
                               {side}_carrier, {side}_dims",
                    conds.join(" AND ")
                );
                let mut stmt = self.conn().prepare_cached(&text)?;
                let refs = p.refs();
                let mut rows = stmt.query(refs.as_slice())?;
                while let Some(r) = rows.next()? {
                    let account: String = r.get(0)?;
                    let sub: [Option<String>; 3] = [r.get(1)?, r.get(2)?, r.get(3)?];
                    let carrier: Option<Id> = r.get(4)?;
                    let dims: Option<DimSetKey> = r.get(5)?;
                    let amount: i64 = r.get(6)?;
                    *out.entry((account.clone(), CarriedSide::plain(sub.clone())))
                        .or_default() -= sign * amount;
                    *out.entry((account, CarriedSide::new(sub, carrier, CarriedDims(dims))))
                        .or_default() += sign * amount;
                }
            }
        }
        Ok(out
            .into_iter()
            .filter(|(_, v)| *v != 0)
            .map(|((account, side), v)| SideBalanceRow {
                account,
                side,
                net: Amount::from_scaled(v),
            })
            .collect())
    }

    /// The net balance (debit − credit) of the leaf accounts under `account` for the cost object
    /// `object` through the end of the day `through`
    /// ([`ReadCtx::cost_object_figures`] from the start of the books).
    pub fn cost_object_net(
        &self,
        org: &Id,
        account: &str,
        object: crate::typed::AnyItemRef,
        through: chrono::NaiveDate,
    ) -> Result<Amount> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read =
            crate::platform::verdict::capture::method(self.capture_key(), "cost_object_net");
        let object = object.id();
        let codes = codes_under(&self.chart()?, account)?;
        let start = chrono::NaiveDate::from_ymd_opt(kernel::MIN_YEAR, 1, 1)
            .ok_or_else(|| Error::internal("початок обліку"))?;
        let net: i64 = self
            .cost_object_figures(org, &codes, start, through)?
            .iter()
            .filter(|((_, carrier), _)| carrier.as_ref() == Some(&object))
            .map(|(_, f)| f.close())
            .sum();
        Ok(Amount::from_scaled(net))
    }

    /// П4: warnings about the entries that the closing step `source` wrote on the closing document
    /// `recorder` of `org` without an analytics type that the rules require on their account. The
    /// side the step carried had none, so the entry is written without it and the closing goes on:
    /// one warning per account and type, with the amount and the number of entries
    /// (`engine.missing_dimension`). Nothing is read for an organization whose rules require no
    /// type (no extra work without analytics).
    pub(crate) fn missing_dimensions(
        &self,
        recorder: &Id,
        org: &Id,
        date: chrono::NaiveDate,
        source: &str,
    ) -> Result<Vec<crate::platform::closing::Diagnostic>> {
        use crate::platform::analytics::resolve::{OrgAnalytics, port_of};
        let Some(port) = port_of(self.app()) else {
            return Ok(Vec::new());
        };
        let mut rules: BTreeMap<chrono::NaiveDate, OrgAnalytics> = BTreeMap::new();
        let first = OrgAnalytics::read(self, port, org, date)?;
        if !first.requires_any() {
            return Ok(Vec::new());
        }
        rules.insert(date, first);
        let chart = self.chart()?;
        // (account, type) → (amount, entries)
        let mut missing: BTreeMap<(String, String), (Amount, usize)> = BTreeMap::new();
        for stored in self
            .recorder_entries(recorder)?
            .into_iter()
            .filter(|e| e.source == source)
        {
            let org_rules = match rules.entry(stored.moment.date) {
                std::collections::btree_map::Entry::Occupied(e) => e.into_mut(),
                std::collections::btree_map::Entry::Vacant(e) => {
                    e.insert(OrgAnalytics::read(self, port, org, stored.moment.date)?)
                }
            };
            let e = &stored.entry;
            for (account, sub, dims) in [
                (e.dr.code(), &e.dr_sub, e.dr_dims),
                (e.cr.code(), &e.cr_sub, e.cr_dims),
            ] {
                if account.is_empty() {
                    continue;
                }
                let pairs = match dims {
                    Some(key) => crate::platform::analytics::dim_set::pairs_of(self.conn(), &key)?,
                    None => BTreeMap::new(),
                };
                for name in org_rules.missing_required(port, &chart, account, sub, &pairs) {
                    let slot = missing
                        .entry((account.to_string(), name))
                        .or_insert((Amount::ZERO, 0));
                    slot.0 += e.amount;
                    slot.1 += 1;
                }
            }
        }
        Ok(missing
            .into_iter()
            .map(|((account, name), (amount, count))| {
                crate::notice::Notice::new(
                    crate::platform::notices::PlatformNotice::MissingDimension,
                    format!(
                        "Рахунок {account}: обов'язкову аналітику «{name}» не перенесено — на рахунку-джерелі її не було; {} грн, проводок: {count}",
                        kernel::format_amount_ua(amount)
                    ),
                )
                .into()
            })
            .collect())
    }

    /// Whether any side of the accounts `codes` ever had a cost object or a set. It reads the
    /// member `BY_ANALYTICS` of the folds (one read of its index; it holds every row this
    /// connection sees).
    fn has_carried_sides(&self, org: &Id, codes: &[String]) -> Result<bool> {
        let folds = self.folds()?;
        let mut p = SqlParams::new();
        let o = p.push(*org);
        let list = p.push_list(codes.iter().cloned());
        let text = format!(
            "SELECT 1 FROM drv_core_gl_analytics_totals
              WHERE org_id = {o} AND account IN {list} AND (carrier <> '' OR dims <> '') LIMIT 1"
        );
        let mut stmt = folds.conn().prepare_cached(&text)?;
        let refs = p.refs();
        let mut rows = stmt.query(refs.as_slice())?;
        Ok(rows.next()?.is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn side(item: &str, dims: u8) -> CarriedSide {
        CarriedSide::new(
            [None, None, Some(item.to_string())],
            None,
            CarriedDims((dims > 0).then(|| DimSetKey::from_bytes([dims; 16]))),
        )
    }

    fn uah(s: &str) -> Amount {
        s.parse().unwrap()
    }

    #[test]
    fn the_parts_add_up_to_the_amount_by_the_largest_remainder() {
        // 100,00 between three rows of 1,00 each: 33,34 + 33,33 + 33,33
        let rows = vec![
            (side("a", 1), uah("1")),
            (side("a", 2), uah("1")),
            (side("a", 3), uah("1")),
        ];
        let parts = split_by_rows(uah("100"), &rows).unwrap();
        let sum: Amount = parts.iter().map(|(_, a)| *a).sum();
        assert_eq!(sum, uah("100"));
        assert_eq!(parts[0].1, uah("33.34"));
    }

    /// A row with a negative balance is first brought to zero, and the rest goes to the positive
    /// rows, so writing off the whole balance leaves no row on 23.
    #[test]
    fn a_row_of_a_negative_balance_is_brought_to_zero_first() {
        let rows = vec![(side("a", 0), uah("300")), (side("b", 0), uah("-100"))];
        let parts = split_by_rows(uah("150"), &rows).unwrap();
        assert_eq!(
            parts,
            vec![(side("a", 0), uah("250")), (side("b", 0), uah("-100"))]
        );
        let whole = split_by_rows(uah("200"), &rows).unwrap();
        assert_eq!(
            whole,
            vec![(side("a", 0), uah("300")), (side("b", 0), uah("-100"))]
        );
        // The sets of one regulated row: the same rule inside it.
        let sets = vec![(side("a", 1), uah("300")), (side("a", 2), uah("-100"))];
        assert_eq!(
            split_by_rows(uah("200"), &sets).unwrap(),
            vec![(side("a", 1), uah("300")), (side("a", 2), uah("-100"))]
        );
    }

    /// П1: the regulated rows first, the sets after. 0,10 is split between [materials; A] 0,43,
    /// [materials; B] 0,43 and [rent] 0,14: the books without the sets give materials 0,86 → 0,09
    /// and rent 0,14 → 0,01 (the largest remainders 0,6 : 0,4), while a split over the three rows
    /// at once would give 0,04 + 0,04 + 0,02, moving a kopeck from materials to rent.
    #[test]
    fn the_sets_do_not_move_a_kopeck_between_the_regulated_rows() {
        let rows = vec![
            (side("materials", 1), uah("0.43")),
            (side("materials", 2), uah("0.43")),
            (side("rent", 0), uah("0.14")),
        ];
        let parts = split_by_rows(uah("0.10"), &rows).unwrap();
        let of = |item: &str| -> Amount {
            parts
                .iter()
                .filter(|(s, _)| s.sub[2].as_deref() == Some(item))
                .map(|(_, a)| *a)
                .sum()
        };
        assert_eq!(of("materials"), uah("0.09"));
        assert_eq!(of("rent"), uah("0.01"));
    }

    /// П1 for a table (step 40, scenario `closing/overhead-kopeck-by-regulated-row`): the shares
    /// 143,33 and 286,67 over the rows of 91 [shop 1; A] 100,00, [shop 1; B] 100,00, [shop 2]
    /// 230,00. Without the sets the first share takes 66,67 of shop 1 and 76,66 of shop 2 (66,6651
    /// : 76,6648); a table over the three rows at once would give 33,33 + 33,33 and 76,67, moving a
    /// kopeck between the divisions.
    #[test]
    fn the_table_does_not_move_a_kopeck_between_the_regulated_rows() {
        let rows = [
            (side("shop1", 1), uah("100")),
            (side("shop1", 2), uah("100")),
            (side("shop2", 0), uah("230")),
        ];
        let keyed: Vec<(CarriedSide, Amount)> =
            rows.iter().map(|(s, a)| (s.regulated(), *a)).collect();
        let cells = allocate_table_regulated(&[uah("143.33"), uah("286.67")], &keyed).unwrap();
        assert_eq!(
            cells,
            vec![
                vec![uah("33.34"), uah("33.33"), uah("76.66")],
                vec![uah("66.66"), uah("66.67"), uah("153.34")],
            ]
        );
    }

    /// The generic split keeps the order of the rows and gives a regulated row its share by the
    /// weights the caller passes (not by the sum of its rows).
    #[test]
    fn the_groups_of_the_caller_set_the_shares_of_the_regulated_rows() {
        let by_weights = |a: Amount, w: &[Amount]| -> Result<Vec<Amount>> {
            let w: Vec<rust_decimal::Decimal> = w.iter().map(|x| x.decimal()).collect();
            Amount::allocate(a, &w).map_err(|e| Error::internal(e.to_string()))
        };
        // 92 weighs 3 (a month of salary) and 93 weighs 1, whatever rows are split now
        let groups = vec![("92", uah("3")), ("93", uah("1"))];
        let rows = vec![
            ("a", "92", uah("1")),
            ("b", "93", uah("5")),
            ("c", "92", uah("1")),
        ];
        let parts = split_regulated_by(uah("100"), groups, rows, by_weights, by_weights).unwrap();
        assert_eq!(
            parts,
            vec![("a", uah("37.50")), ("b", uah("25")), ("c", uah("37.50"))]
        );
        let orphan = split_regulated_by(
            uah("1"),
            vec![("92", uah("1"))],
            vec![("a", "93", uah("1"))],
            by_weights,
            by_weights,
        );
        assert!(orphan.is_err());
    }

    #[test]
    fn a_storno_without_positive_rows_is_split_by_the_weights_given() {
        let rows = vec![(side("a", 1), uah("-30")), (side("a", 2), uah("-10"))];
        let parts = split_by_rows(uah("-20"), &rows).unwrap();
        assert_eq!(
            parts,
            vec![(side("a", 1), uah("-15")), (side("a", 2), uah("-5"))]
        );
    }

    #[test]
    fn an_amount_without_rows_is_an_error() {
        assert!(split_by_rows(uah("1"), &[]).is_err());
        assert!(split_by_rows(Amount::ZERO, &[]).unwrap().is_empty());
    }

    proptest::proptest! {
        /// П1: the parts add up to the amount whatever the sets of the rows are, and the amount of
        /// a row does not depend on the set it carries (the same weights with other keys give the
        /// same parts).
        #[test]
        fn the_split_does_not_depend_on_the_sets(
            amount in 1i64..10_000_000,
            weights in proptest::collection::vec(1i64..1_000_000, 1..6),
            keys in proptest::collection::vec(0u8..4, 6),
        ) {
            let with: Vec<(CarriedSide, Amount)> = weights.iter().enumerate()
                .map(|(i, w)| (side(&i.to_string(), keys[i]), Amount::from_scaled(*w)))
                .collect();
            let without: Vec<(CarriedSide, Amount)> = weights.iter().enumerate()
                .map(|(i, w)| (side(&i.to_string(), 0), Amount::from_scaled(*w)))
                .collect();
            let a = split_by_rows(Amount::from_scaled(amount), &with).unwrap();
            let b = split_by_rows(Amount::from_scaled(amount), &without).unwrap();
            let sum: Amount = a.iter().map(|(_, x)| *x).sum();
            proptest::prop_assert_eq!(sum, Amount::from_scaled(amount));
            let parts_a: Vec<Amount> = a.iter().map(|(_, x)| *x).collect();
            let parts_b: Vec<Amount> = b.iter().map(|(_, x)| *x).collect();
            proptest::prop_assert_eq!(parts_a, parts_b);
        }

        /// П1 for a table: when the balance rows of an item are cut into sets of any balances,
        /// every receiver gets the same cell of each regulated row as in the table without the
        /// sets, and every row is credited exactly its balance.
        #[test]
        fn the_table_gives_each_regulated_row_its_own_cells(
            rows in proptest::collection::vec((0u8..3, 1u8..4, -300_000i64..1_000_000), 1..8),
            weights in proptest::collection::vec(1i64..1_000_000, 1..5),
        ) {
            let items = ["shop1", "shop2", "shop3"];
            let with: Vec<(CarriedSide, Amount)> = rows.iter()
                .map(|(item, set, w)| (side(items[*item as usize], *set), Amount::from_scaled(*w)))
                .collect();
            let total: Amount = with.iter().map(|(_, a)| *a).sum();
            let w: Vec<rust_decimal::Decimal> =
                weights.iter().map(|x| rust_decimal::Decimal::from(*x)).collect();
            let parts = Amount::allocate(total, &w).unwrap();
            let keyed: Vec<(CarriedSide, Amount)> =
                with.iter().map(|(s, a)| (s.regulated(), *a)).collect();
            let cells = allocate_table_regulated(&parts, &keyed).unwrap();
            let mut plain: Vec<(CarriedSide, Amount)> = Vec::new();
            for (k, a) in &keyed {
                match plain.iter_mut().find(|(p, _)| p == k) {
                    Some((_, sum)) => *sum += *a,
                    None => plain.push((k.clone(), *a)),
                }
            }
            let nets: Vec<Amount> = plain.iter().map(|(_, a)| *a).collect();
            let without = Amount::allocate_table(&parts, &nets).unwrap();
            for (i, part) in parts.iter().enumerate() {
                proptest::prop_assert_eq!(cells[i].iter().copied().sum::<Amount>(), *part);
                for (g, (k, _)) in plain.iter().enumerate() {
                    let of_key: Amount = keyed.iter().zip(&cells[i])
                        .filter(|((s, _), _)| s == k)
                        .map(|(_, c)| *c)
                        .sum();
                    proptest::prop_assert_eq!(of_key, without[i][g]);
                }
            }
            for (j, (_, net)) in with.iter().enumerate() {
                proptest::prop_assert_eq!(cells.iter().map(|r| r[j]).sum::<Amount>(), *net);
            }
        }

        /// П1 («ті самі суми за рахунком, аналітикою рахунку й носієм»): when the rows of a
        /// regulated row are cut into sets of any balances, of any sign, that regulated row gets,
        /// to the kopeck, the same part as in the books without the sets.
        #[test]
        fn the_sets_give_each_regulated_row_its_own_part(
            amount in -1_000_000i64..10_000_000,
            rows in proptest::collection::vec(
                (0u8..3, 1u8..4, -300_000i64..1_000_000),
                1..10,
            ),
        ) {
            let items = ["materials", "rent", "salary"];
            let with: Vec<(CarriedSide, Amount)> = rows.iter()
                .map(|(item, set, w)| (side(items[*item as usize], *set), Amount::from_scaled(*w)))
                .collect();
            let mut plain: Vec<(CarriedSide, Amount)> = Vec::new();
            for (s, a) in &with {
                let key = side(s.sub[2].as_deref().unwrap_or_default(), 0);
                match plain.iter_mut().find(|(k, _)| *k == key) {
                    Some((_, sum)) => *sum += *a,
                    None => plain.push((key, *a)),
                }
            }
            let amount = Amount::from_scaled(amount);
            let a = split_by_rows(amount, &with);
            let b = split_by_rows(amount, &plain);
            proptest::prop_assert_eq!(a.is_ok(), b.is_ok());
            let (Ok(a), Ok(b)) = (a, b) else { return Ok(()); };
            let sum: Amount = a.iter().map(|(_, x)| *x).sum();
            proptest::prop_assert_eq!(sum, amount);
            for (key, part) in &b {
                let of_key: Amount = a.iter()
                    .filter(|(s, _)| s.sub == key.sub)
                    .map(|(_, x)| *x)
                    .sum();
                proptest::prop_assert_eq!(of_key, *part);
            }
        }
    }
}
