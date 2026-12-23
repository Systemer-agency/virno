//! Negative balance control for registers with `control_negative` (stock, cash).
//!
//! Two rules apply when a document's movements are written or removed:
//!
//! 1. **The document's own write-offs** ([`WriteCtx::check_negative`]): a change to the document
//!    must not make the balance of a key it writes off negative (or more negative than before the
//!    change), either right after the document or at any *later* moment. A back-dated issue that is
//!    covered on its own date but takes goods or money that a later document has already spent is
//!    rejected, and the rejection names that document: cash cannot be spent before it is received
//!    (Положення про ведення касових операцій у національній валюті, постанова НБУ від 29.12.2017
//!    № 148), money cannot leave a bank account beyond its balance, and stock is written off only
//!    from what was received (П(С)БО 9 «Запаси», п. 16) (unverified). The comparison is with the
//!    balances before the change, so reposting unchanged data (`doc.repost` of a range) never fails
//!    on shortages it did not cause.
//! 2. **Removed or reduced receipts** ([`ReceiptSnapshot`] + [`WriteCtx::check_receipts`]):
//!    unposting, marking for deletion or reposting a document with smaller or later receipts must
//!    not leave a *later* document short. For every key on which the document had receipts, the
//!    running balance after each later moment is compared with the balance at that moment before
//!    the change; a balance that is negative and lower than before is a shortage of the document at
//!    that moment. The document's own write-offs are left out of this comparison, since rule 1
//!    covers them, so a repost behaves exactly like the first posting of the same data.
//!
//! Where the accounting policy allows negative stock, the control is off for the moments of those
//! months. For the closing, [`ReadCtx::negative_spans`] lists the negative balances that still
//! exist (allowed by the policy or entered before the control): every interval of a period during
//! which a key was below zero, not only the balance at the end of the period.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use chrono::NaiveDate;
use kernel::{Id, Moment, MomentBound, Period};
use serde_json::json;

use crate::ctx::{ReadCtx, WriteCtx};
use crate::document::Document;
use crate::error::{Error, Result, Shortage, ShortageDocument};
use crate::platform::ledger::registers::{
    DimCond, DimFilter, MovementQuery, RegRow, RegisterDef, ResValue, ResourceKind, SqlParams,
};
use crate::platform::sql;

/// Values of a register's control dimensions (`None`: an empty dimension).
type ControlKey = Vec<Option<String>>;

/// `(register, organization, control key)`.
type ProbeKey = (String, Id, ControlKey);

/// Changes of a controlled resource by one document, per moment.
type Increases = BTreeMap<Moment, i64>;

/// Per key and control resource index: the changes of one document.
type Contributions = BTreeMap<(ProbeKey, usize), Increases>;

/// The movements of a document on controlled keys, taken before its movements are removed or
/// replaced.
#[derive(Debug, Default)]
pub(crate) struct ReceiptSnapshot {
    recorder: Option<Id>,
    /// Balance increases before the change (rule 2).
    receipts: Contributions,
    /// All changes, receipts and write-offs, before the change (rule 1).
    changes: Contributions,
}

/// An interval of a period during which the balance of a controlled key was below zero
/// ([`ReadCtx::negative_spans`]).
#[derive(Debug, Clone, PartialEq)]
pub struct NegativeSpan {
    /// Human description of the key, e.g. «Склад: Основний; Номенклатура: Цукор».
    pub key: String,
    /// Dimension values (ids/codes) of the control key by dimension name.
    pub dims: serde_json::Map<String, serde_json::Value>,
    /// The control resource (`qty`, `curAmount`).
    pub resource: String,
    /// Its label («Кількість»).
    pub resource_label: String,
    /// The first day the balance was negative (the first day of the period when it was
    /// negative already before the period).
    pub from: NaiveDate,
    /// The last day the balance was negative; `None` if it is still negative at the end of the
    /// period.
    pub until: Option<NaiveDate>,
    /// The lowest balance within the interval.
    pub min: ResValue,
    /// The day of the lowest balance.
    pub min_date: NaiveDate,
    /// The document after which the balance became negative; `None` when it was negative
    /// before the period.
    pub document: Option<ShortageDocument>,
}

/// Scaled stored value of a resource (values read from the database always fit `i64`).
fn scaled(v: &ResValue) -> i64 {
    match v {
        ResValue::Amount(a) => a.to_scaled(),
        ResValue::Qty(q) => q.to_scaled(),
        ResValue::Int(i) => *i,
    }
}

fn unscaled(kind: ResourceKind, v: i64) -> ResValue {
    match kind {
        ResourceKind::Amount => ResValue::Amount(kernel::Amount::from_scaled(v)),
        ResourceKind::Qty => ResValue::Qty(kernel::Qty::from_scaled(v)),
        ResourceKind::Int => ResValue::Int(v),
    }
}

/// The scaled value of the controlled resource `name` in a row of its register; an error if the row
/// has none (the control's names are checked when the application is built).
fn resource_scaled(row: &RegRow, name: &str) -> Result<i64> {
    row.values
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, v)| scaled(v))
        .ok_or_else(|| Error::internal(format!("у рядку регістра немає ресурсу контролю «{name}»")))
}

fn format_scaled(kind: ResourceKind, v: i64) -> String {
    match kind {
        ResourceKind::Amount => kernel::Amount::from_scaled(v).to_string(),
        ResourceKind::Qty => kernel::Qty::from_scaled(v).to_string(),
        ResourceKind::Int => v.to_string(),
    }
}

/// The balance as the accountant reads it in the message: amounts `-1 250,00`, quantities
/// `-8`, `-2,5` (as in printed forms and module messages).
fn format_scaled_ua(kind: ResourceKind, v: i64) -> String {
    match kind {
        ResourceKind::Amount => kernel::format_amount_ua(kernel::Amount::from_scaled(v)),
        ResourceKind::Qty => kernel::format_qty_ua(kernel::Qty::from_scaled(v)),
        ResourceKind::Int => kernel::format_qty_ua(kernel::Qty::from_int(v)),
    }
}

fn control_key(def: &RegisterDef, row: &RegRow) -> ControlKey {
    def.control_dims
        .iter()
        .map(|d| row.dim(d).map(str::to_string))
        .collect()
}

fn key_filter(def: &RegisterDef, key: &ControlKey) -> DimFilter {
    let mut filter = DimFilter::new();
    for (d, v) in def.control_dims.iter().zip(key) {
        filter = match v {
            Some(v) => filter.eq(d, v),
            None => filter.is_null(d),
        };
    }
    filter
}

/// `after − before` per moment, without moments where nothing changed.
fn difference(before: Option<&Increases>, after: Option<&Increases>) -> BTreeMap<Moment, i64> {
    let mut delta: BTreeMap<Moment, i64> = BTreeMap::new();
    for (m, v) in after.into_iter().flatten() {
        *delta.entry(*m).or_default() += v;
    }
    for (m, v) in before.into_iter().flatten() {
        *delta.entry(*m).or_default() -= v;
    }
    delta.retain(|_, v| *v != 0);
    delta
}

impl ReadCtx<'_> {
    /// Human description of a control key («Склад: Основний; Номенклатура: Цукор») and its
    /// dimension values.
    fn describe_key(
        &self,
        def: &RegisterDef,
        key: &ControlKey,
    ) -> Result<(String, serde_json::Map<String, serde_json::Value>)> {
        let names = self.names();
        let mut dims = serde_json::Map::new();
        let mut parts = Vec::new();
        for (d, v) in def.control_dims.iter().zip(key) {
            let dd = &def.dims[def.dim_index(d)?];
            // An enumeration dimension shows its code's label («Банківський рахунок», not «BANK»),
            // a reference shows the item's name.
            let label_of = |v: &str| {
                dd.values
                    .as_ref()
                    .and_then(|vs| vs.iter().find(|x| x.value == v))
                    .map(|x| x.label.clone())
            };
            let shown = match (v, &dd.ref_type) {
                (Some(v), Some(_)) => names.get(v),
                (Some(v), None) => label_of(v).unwrap_or_else(|| v.clone()),
                (None, _) => "—".to_string(),
            };
            parts.push(format!("{}: {shown}", dd.label));
            dims.insert(d.clone(), json!(v));
        }
        Ok((parts.join("; "), dims))
    }

    /// The lowest allowed balance of a control key, scaled: `0`, or the floor set by
    /// [`crate::AppBuilder::negative_floor`] (a bank account overdraft).
    fn negative_floor(&self, def: &RegisterDef, org: &Id, key: &ControlKey) -> Result<i64> {
        let Some(floor) = self.app().negative_floor(&def.code) else {
            return Ok(0);
        };
        let mut dims = serde_json::Map::new();
        for (d, v) in def.control_dims.iter().zip(key) {
            dims.insert(d.clone(), json!(v));
        }
        Ok(floor(self, org, &dims)?.min(0))
    }

    /// Whether the organization's policy on `date` turns off the control of `def` for the key: the
    /// policy flag is set and the key is in the register's scope
    /// ([`crate::AppBuilder::negative_scope`]; with no scope, every key).
    fn control_disabled(
        &self,
        def: &RegisterDef,
        org: &Id,
        date: kernel::Date,
        key: &ControlKey,
        cache: &mut HashMap<Period, bool>,
    ) -> Result<bool> {
        let Some(flag) = &def.negative_policy_flag else {
            return Ok(false);
        };
        // The policy changes only from the first day of a month.
        let period = Period::of(date);
        let allowed = match cache.get(&period) {
            Some(v) => *v,
            None => {
                let v = self.policy_record(org, date)?.negative_allowed(flag)?;
                cache.insert(period, v);
                v
            }
        };
        if !allowed {
            return Ok(false);
        }
        let mut dims = serde_json::Map::new();
        for (d, v) in def.control_dims.iter().zip(key) {
            dims.insert(d.clone(), json!(v));
        }
        self.in_negative_scope(&def.code, org, &dims)
    }

    /// Whether the key with control dimensions `dims` is in the scope of the register on which a
    /// policy flag lifts the control ([`crate::AppBuilder::negative_scope`]; with no scope, every
    /// key).
    fn in_negative_scope(
        &self,
        register: &str,
        org: &Id,
        dims: &serde_json::Map<String, serde_json::Value>,
    ) -> Result<bool> {
        match self.app().negative_scope(register) {
            Some(scope) => scope(self, org, dims),
            None => Ok(true),
        }
    }

    /// Whether the organization may have a negative balance of register `register` on `date` for
    /// the key with control dimensions `dims` (by name): the register is controlled
    /// `unless_policy`, the policy sets the flag, and the key is in the register's scope
    /// ([`crate::AppBuilder::negative_scope`]: `stock` only on a retail warehouse). The ledger
    /// control, the costing and the closing checks all use this one rule.
    pub fn negative_allowed_on(
        &self,
        register: &str,
        org: &Id,
        date: kernel::Date,
        dims: &serde_json::Map<String, serde_json::Value>,
    ) -> Result<bool> {
        let def = self.app().register_def(register)?;
        let Some(flag) = &def.negative_policy_flag else {
            return Ok(false);
        };
        if !self.policy_record(org, date)?.negative_allowed(flag)? {
            return Ok(false);
        }
        self.in_negative_scope(register, org, dims)
    }

    /// Signed changes of a recorder on controlled keys, per key, resource and moment:
    /// `(receipts only, all changes)`.
    fn contributions_of(&self, recorder: &Id) -> Result<(Contributions, Contributions)> {
        let app = self.app();
        let mut receipts = Contributions::new();
        let mut all = Contributions::new();
        for m in self.recorder_movements(recorder)? {
            let Ok(def) = app.register_def(&m.register) else {
                continue;
            };
            if !def.control_negative {
                continue;
            }
            for (idx, res_name) in def.control_resources.iter().enumerate() {
                let contribution = i64::from(m.sign) * resource_scaled(&m.row, res_name)?;
                if contribution == 0 {
                    continue;
                }
                let key = ((def.code.clone(), m.org, control_key(def, &m.row)), idx);
                if contribution > 0 {
                    *receipts
                        .entry(key.clone())
                        .or_default()
                        .entry(m.moment)
                        .or_default() += contribution;
                }
                *all.entry(key).or_default().entry(m.moment).or_default() += contribution;
            }
        }
        Ok((receipts, all))
    }

    /// Walks the running balance of a key from `from` on and returns the first moment whose balance
    /// is negative and lower than before the change (`delta`: the change of the recorder's
    /// movements per moment, after − before). With `own_writeoffs == false` the recorder's own
    /// write-offs are left out of the balance (in rule 2, because rule 1 covers them).
    #[expect(
        clippy::too_many_arguments,
        reason = "the separate inputs of one step; grouping them is a separate refactor"
    )]
    pub(crate) fn first_shortage(
        &self,
        def: &RegisterDef,
        org: &Id,
        key: &ControlKey,
        res_name: &str,
        recorder: &Id,
        delta: &BTreeMap<Moment, i64>,
        own_writeoffs: bool,
        policy_cache: &mut HashMap<Period, bool>,
    ) -> Result<Option<Shortage>> {
        let Some(from) = delta.keys().next().copied() else {
            return Ok(None);
        };
        let res_idx = def.resource_index(res_name)?;
        let res = &def.resources[res_idx];
        let col = sql::res(res_idx + 1);
        let filter = key_filter(def, key);
        let conds = |p: &mut SqlParams| -> Result<String> {
            let reg = p.push(def.code.clone());
            let o = p.push(*org);
            let mut c = vec![format!("register = {reg}"), format!("org_id = {o}")];
            if !own_writeoffs {
                let rec = p.push(*recorder);
                c.push(format!("NOT (recorder_id = {rec} AND sign * {col} < 0)"));
            }
            for (dim, cond) in filter.conds() {
                let dcol = sql::dim(def.dim_index(dim)? + 1);
                match cond {
                    DimCond::Eq(v) => {
                        let ph = p.push(v.clone());
                        c.push(format!("{dcol} = {ph}"));
                    }
                    DimCond::IsNull => c.push(format!("{dcol} IS NULL")),
                    DimCond::In(_) | DimCond::Between(..) => {
                        return Err(Error::internal("ключ контролю залишків без умови «в»"));
                    }
                }
            }
            Ok(c.join(" AND "))
        };
        // Changes at every moment from `from` on.
        let mut p = SqlParams::new();
        let where_sql = conds(&mut p)?;
        let after_from = p.excluded(MomentBound::Before(from), "");
        let mut stmt = self.conn().prepare_cached(&format!(
            "SELECT date, seq, SUM(sign * {col}) FROM led_core_reg_movements WHERE {where_sql} AND {after_from}
             GROUP BY date, seq ORDER BY date, seq"
        ))?;
        let points: Vec<(Moment, i64)> = stmt
            .query_map(p.refs().as_slice(), |r| {
                Ok((Moment::new(r.get(0)?, r.get(1)?), r.get(2)?))
            })?
            .collect::<rusqlite::Result<_>>()?;
        let floor = self.negative_floor(def, org, key)?;
        // The balance just before `from`, read only when a moment needs it. A change that adds to
        // the key (a receipt) never does, and summing the key's whole history before `from` is the
        // control's costly read.
        let mut base: Option<i64> = None;
        let mut changes = 0i64;
        let mut cumulative = 0i64;
        let mut deltas = delta.iter().peekable();
        for (moment, change) in points {
            changes += change;
            while let Some((m, d)) = deltas.peek() {
                if **m > moment {
                    break;
                }
                cumulative += **d;
                deltas.next();
            }
            if cumulative >= 0 {
                continue;
            }
            let base = match base {
                Some(b) => b,
                None => {
                    let mut p = SqlParams::new();
                    let where_sql = conds(&mut p)?;
                    let before_from = if super::registers::keyed(def, &filter) {
                        p.included_by_key(MomentBound::Before(from), "")
                    } else {
                        p.included(MomentBound::Before(from), "")
                    };
                    let b: i64 = self
                        .conn()
                        .prepare_cached(&format!(
                            "SELECT COALESCE(SUM(sign * {col}), 0) FROM led_core_reg_movements
                             WHERE {where_sql} AND {before_from}"
                        ))?
                        .query_row(p.refs().as_slice(), |r| r.get(0))?;
                    *base.insert(b)
                }
            };
            let running = base + changes;
            if running >= floor {
                continue;
            }
            if self.control_disabled(def, org, moment.date, key, policy_cache)? {
                continue;
            }
            let document = self.document_at(def, org, &filter, moment, Some(recorder))?;
            let (mut text, dims) = self.describe_key(def, key)?;
            if floor < 0 {
                text.push_str(&format!(
                    "; допустимий від'ємний залишок (овердрафт) — до −{}",
                    format_scaled_ua(res.kind, -floor)
                ));
            }
            return Ok(Some(Shortage {
                key: text,
                resource: res.label.clone(),
                balance: format_scaled(res.kind, running),
                balance_text: format_scaled_ua(res.kind, running),
                dims,
                document,
            }));
        }
        Ok(None)
    }

    /// A document with movements on the key at a moment (the one left short, or the one that made
    /// the balance negative). A document other than `recorder` is preferred, since the recorder is
    /// the one being changed.
    fn document_at(
        &self,
        def: &RegisterDef,
        org: &Id,
        filter: &DimFilter,
        moment: Moment,
        recorder: Option<&Id>,
    ) -> Result<Option<ShortageDocument>> {
        let mut q = MovementQuery::new(&def.code, *org).filter(filter.clone());
        q.after = Some(MomentBound::Before(moment));
        q.through = Some(MomentBound::Through(moment));
        let rows = self.movements(&q)?;
        let Some(id) = rows
            .iter()
            .map(|m| m.recorder_id)
            .find(|id| Some(id) != recorder)
            .or_else(|| rows.first().map(|m| m.recorder_id))
        else {
            return Ok(None);
        };
        let title = self.document_title(&id)?.unwrap_or_else(|| id.to_string());
        Ok(Some(ShortageDocument {
            id,
            title,
            date: moment.date,
        }))
    }

    /// Every interval within `from..=to` during which a control key of `register` (a register with
    /// `control_negative`) had a negative balance of a control resource, in key and date order. The
    /// balance is checked after every moment, so a shortage that recovered before the end of the
    /// period is listed too (the closing reports such balances: a bank account or a cash desk
    /// cannot be below zero even for a day). The policy is not applied: the caller decides whether
    /// a negative balance is an error or a warning. A register without the control has no spans.
    pub fn negative_spans(
        &self,
        register: &str,
        org: &Id,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<Vec<NegativeSpan>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read = crate::platform::verdict::capture::method(self.capture_key(), "negative_spans");
        crate::platform::verdict::capture::note_movements(self.capture_key(), register, org);
        let def = self.app().register_def(register)?;
        if !def.control_negative || from > to {
            return Ok(Vec::new());
        }
        let dim_cols: Vec<String> = def
            .control_dims
            .iter()
            .map(|d| Ok(sql::dim(def.dim_index(d)? + 1).to_string()))
            .collect::<Result<_>>()?;
        let dims_sql = dim_cols.join(", ");
        let n = dim_cols.len();
        let read_key = |r: &rusqlite::Row<'_>| -> rusqlite::Result<ControlKey> {
            (0..n).map(|i| r.get::<_, Option<String>>(i)).collect()
        };
        let mut out = Vec::new();
        for res_name in &def.control_resources {
            let res_idx = def.resource_index(res_name)?;
            let res = &def.resources[res_idx];
            let col = sql::res(res_idx + 1);
            // Balances before the period, per key.
            let mut p = SqlParams::new();
            let reg = p.push(def.code.clone());
            let o = p.push(*org);
            let before_period = p.included(MomentBound::start_of_day(from), "");
            let mut stmt = self.conn().prepare_cached(&format!(
                "SELECT {dims_sql}, SUM(sign * {col}) FROM led_core_reg_movements
                 WHERE register = {reg} AND org_id = {o} AND {before_period} GROUP BY {dims_sql}"
            ))?;
            let opening: BTreeMap<ControlKey, i64> = stmt
                .query_map(p.refs().as_slice(), |r| Ok((read_key(r)?, r.get(n)?)))?
                .collect::<rusqlite::Result<_>>()?;
            // Changes within the period, per key and moment.
            let mut p = SqlParams::new();
            let reg = p.push(def.code.clone());
            let o = p.push(*org);
            let after_start = p.excluded(MomentBound::start_of_day(from), "");
            let through_end = p.included(MomentBound::end_of_day(to), "");
            let mut stmt = self.conn().prepare_cached(&format!(
                "SELECT {dims_sql}, date, seq, SUM(sign * {col}) FROM led_core_reg_movements
                 WHERE register = {reg} AND org_id = {o} AND {after_start} AND {through_end}
                 GROUP BY {dims_sql}, date, seq ORDER BY {dims_sql}, date, seq"
            ))?;
            let mut points: BTreeMap<ControlKey, Vec<(Moment, i64)>> = BTreeMap::new();
            for row in stmt.query_map(p.refs().as_slice(), |r| {
                Ok((
                    read_key(r)?,
                    Moment::new(r.get(n)?, r.get(n + 1)?),
                    r.get::<_, i64>(n + 2)?,
                ))
            })? {
                let (key, moment, change) = row?;
                points.entry(key).or_default().push((moment, change));
            }
            let keys: BTreeSet<&ControlKey> = opening.keys().chain(points.keys()).collect();
            for key in keys {
                let floor = self.negative_floor(def, org, key)?;
                let mut running = opening.get(key).copied().unwrap_or(0);
                // (start date, start moment of the document, min, min date)
                let mut open: Option<(NaiveDate, Option<Moment>, i64, NaiveDate)> =
                    (running < floor).then_some((from, None, running, from));
                let mut spans = Vec::new();
                for &(moment, change) in points.get(key).map(Vec::as_slice).unwrap_or(&[]) {
                    running += change;
                    open = match open.take() {
                        Some((start, at, min, min_date)) if running < floor => {
                            if running < min {
                                Some((start, at, running, moment.date))
                            } else {
                                Some((start, at, min, min_date))
                            }
                        }
                        Some((start, at, min, min_date)) => {
                            let until = kernel::dates::prev_day(moment.date).max(start);
                            spans.push((start, at, Some(until), min, min_date));
                            None
                        }
                        None if running < floor => {
                            Some((moment.date, Some(moment), running, moment.date))
                        }
                        None => None,
                    };
                }
                if let Some((start, at, min, min_date)) = open {
                    spans.push((start, at, None, min, min_date));
                }
                if spans.is_empty() {
                    continue;
                }
                let (text, dims) = self.describe_key(def, key)?;
                let filter = key_filter(def, key);
                for (start, at, until, min, min_date) in spans {
                    let document = match at {
                        Some(m) => self.document_at(def, org, &filter, m, None)?,
                        None => None,
                    };
                    out.push(NegativeSpan {
                        key: text.clone(),
                        dims: dims.clone(),
                        resource: res_name.clone(),
                        resource_label: res.label.clone(),
                        from: start,
                        until,
                        min: unscaled(res.kind, min),
                        min_date,
                        document,
                    });
                }
            }
        }
        Ok(out)
    }
}

impl WriteCtx<'_> {
    /// Rule 1: the balance of every key the document writes off must not become negative (or lower
    /// than it was) right after the document, and no later moment of the key may become negative or
    /// more negative than before the change (`before`: the document's movements before it was
    /// (re)written). Moments in months whose policy allows negative balances of the register are
    /// not controlled.
    pub(crate) fn check_negative(
        &mut self,
        doc: &Document,
        before: &ReceiptSnapshot,
    ) -> Result<()> {
        let app = self.app();
        let movements = self.recorder_movements(&doc.id)?;
        let (_, now) = self.contributions_of(&doc.id)?;
        let mut cache = HashMap::new();
        for def in app.register_defs().filter(|d| d.control_negative) {
            let mut keys: BTreeSet<(Id, ControlKey)> = Default::default();
            for m in movements
                .iter()
                .filter(|m| m.register == def.code && m.sign < 0)
            {
                keys.insert((m.org, control_key(def, &m.row)));
            }
            if keys.is_empty() {
                continue;
            }
            let delta_of = |org: &Id, key: &ControlKey, idx: usize| {
                let probe = ((def.code.clone(), *org, key.clone()), idx);
                difference(before.changes.get(&probe), now.get(&probe))
            };
            let mut shortages = Vec::new();
            for (org, key) in &keys {
                if self.control_disabled(def, &doc.org, doc.date, key, &mut cache)? {
                    continue;
                }
                let bal = self.balance_total(
                    &def.code,
                    org,
                    MomentBound::Through(doc.moment()),
                    &key_filter(def, key),
                )?;
                for (idx, res_name) in def.control_resources.iter().enumerate() {
                    let res = &def.resources[def.resource_index(res_name)?];
                    let value = resource_scaled(&bal, res_name)?;
                    // Only a balance that the change made negative or lower counts: reposting
                    // unchanged data over a shortage left by others (or allowed earlier) passes.
                    let made_lower = delta_of(org, key, idx)
                        .range(..=doc.moment())
                        .map(|(_, v)| v)
                        .sum::<i64>()
                        < 0;
                    let floor = self.negative_floor(def, org, key)?;
                    if value < floor && made_lower {
                        let (mut text, dims) = self.describe_key(def, key)?;
                        if floor < 0 {
                            text.push_str(&format!(
                                "; допустимий від'ємний залишок (овердрафт) — до −{}",
                                format_scaled_ua(res.kind, -floor)
                            ));
                        }
                        shortages.push(Shortage {
                            key: text,
                            resource: res.label.clone(),
                            balance: format_scaled(res.kind, value),
                            balance_text: format_scaled_ua(res.kind, value),
                            dims,
                            document: None,
                        });
                    }
                }
            }
            if shortages.is_empty() {
                // Later moments: a back-dated write-off must not spend what a later document
                // has already spent.
                for (org, key) in &keys {
                    for (idx, res_name) in def.control_resources.iter().enumerate() {
                        let delta = delta_of(org, key, idx);
                        if let Some(s) = self.first_shortage(
                            def, org, key, res_name, &doc.id, &delta, true, &mut cache,
                        )? {
                            shortages.push(s);
                            break;
                        }
                    }
                }
            }
            if !shortages.is_empty() {
                return Err(Error::InsufficientStock {
                    register: def.code.clone(),
                    register_label: def.label.clone(),
                    shortages,
                });
            }
        }
        Ok(())
    }

    /// Snapshots a document's movements on controlled keys before they are removed or replaced
    /// (rules 1 and 2).
    pub(crate) fn receipt_snapshot(&self, recorder: &Id) -> Result<ReceiptSnapshot> {
        let (receipts, changes) = self.contributions_of(recorder)?;
        Ok(ReceiptSnapshot {
            recorder: Some(*recorder),
            receipts,
            changes,
        })
    }

    /// Rule 2: after the document's movements were removed or replaced (and the calculators
    /// ran), no later document may be left short by receipts that disappeared, shrank or moved
    /// later.
    pub(crate) fn check_receipts(&mut self, snapshot: ReceiptSnapshot) -> Result<()> {
        let Some(recorder) = snapshot.recorder else {
            return Ok(());
        };
        if snapshot.receipts.is_empty() {
            return Ok(());
        }
        let app = self.app();
        let (now, _) = self.contributions_of(&recorder)?;
        let mut cache: HashMap<(Id, String), HashMap<Period, bool>> = HashMap::new();
        for ((probe, idx), before) in snapshot.receipts {
            let after = now.get(&(probe.clone(), idx));
            if after == Some(&before) {
                continue;
            }
            let (register, org, key) = probe;
            let def = app.register_def(&register)?.clone();
            let res_name = def.control_resources[idx].clone();
            // Change of the document's receipts (after − before) per moment, from the first
            // moment the document had receipts on.
            let Some(first) = before.keys().next().copied() else {
                continue;
            };
            let mut delta = difference(Some(&before), after);
            delta.entry(first).or_insert(0);
            let cache = cache.entry((org, register.clone())).or_default();
            if let Some(shortage) =
                self.first_shortage(&def, &org, &key, &res_name, &recorder, &delta, false, cache)?
            {
                return Err(Error::InsufficientStock {
                    register: def.code.clone(),
                    register_label: def.label.clone(),
                    shortages: vec![shortage],
                });
            }
        }
        Ok(())
    }
}
