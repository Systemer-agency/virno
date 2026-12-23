//! Verifies the stored (incremental) cost of an organization against a full recalculation from
//! scratch made inside a rolled-back savepoint (`inventory.costing.check`); nothing is changed.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use chrono::NaiveDate;
use engine::prelude::*;
use schemars::JsonSchema;
use serde::Serialize;

use super::run::{CostingRun, KeyOrder, Mode};
use crate::domain::costing::{EntryRow, MovRow, StockKey};
use engine::stock::store::{self, Layouts};

use crate::queries::costing_checkpoints as checkpoints;

/// Expected and actual values of a verification difference.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "InventoryQtyAmount")]
pub struct QtyAmount {
    pub qty: Qty,
    pub amount: Amount,
}

/// What a [`CostingDiff`] is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, engine::CodeEnum)]
pub enum CostingDiffKind {
    /// Derived movements/entries of a costing request.
    #[value(code = "cost")]
    Cost,
    /// A stored checkpoint state.
    #[value(code = "checkpoint")]
    Checkpoint,
}

/// A difference between the stored (incremental) result and the full recalculation.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "InventoryCostingDiff")]
pub struct CostingDiff {
    /// `cost`: derived movements/entries of a costing request; `checkpoint`: a stored checkpoint
    /// state.
    #[schemars(extend("enum" = <CostingDiffKind as engine::codes::CodeEnum>::CODES))]
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub doc_id: Option<Id>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub document: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line_no: Option<i64>,
    pub date: NaiveDate,
    pub warehouse: Option<Id>,
    #[serde(rename = "warehouse$")]
    pub warehouse_name: String,
    pub item: Option<Id>,
    #[serde(rename = "item$")]
    pub item_name: String,
    pub actual: Option<QtyAmount>,
    pub expected: Option<QtyAmount>,
    pub message: String,
}

/// Result of `inventory.costing.check`.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[schemars(rename = "InventoryVerifyReport")]
pub struct VerifyReport {
    pub ok: bool,
    pub diffs: Vec<CostingDiff>,
}

#[derive(Debug, Default)]
struct Snapshot {
    movements: BTreeMap<(Id, i64), Vec<MovRow>>,
    entries: BTreeMap<(Id, i64), Vec<EntryRow>>,
}

impl Snapshot {
    fn load(ctx: &ReadCtx<'_>, layouts: &Layouts, org: &Id) -> Result<Snapshot> {
        let mut s = Snapshot::default();
        for (k, m) in store::all_derived_movements(ctx, layouts, org)? {
            s.movements.entry(k).or_default().push(m);
        }
        for (k, e) in store::all_derived_entries(ctx, org)? {
            s.entries.entry(k).or_default().push(e);
        }
        Ok(s)
    }
}

fn written_off(rows: Option<&Vec<MovRow>>) -> Option<QtyAmount> {
    let rows = rows?;
    let mut qty = Qty::ZERO;
    let mut amount = Amount::ZERO;
    for m in rows.iter().filter(|m| m.sign < 0) {
        qty += m.qty;
        amount += m.amount;
    }
    Some(QtyAmount { qty, amount })
}

/// A key's place as the accountant reads it: the warehouse, or the location values of another
/// valued register («ТОВ «Комісіонер», Договір комісії №К-15, COMMISSION»).
fn place_name(names: &engine::Names<'_>, key: &StockKey) -> String {
    key.location
        .values()
        .iter()
        .map(|v| names.get(v))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Compares the stored derived rows and checkpoints of an organization with a full recalculation
/// from scratch made inside a rolled-back savepoint.
///
/// `tx` is the context of the calculator `inventory.costing` ([`engine::DerivedTx`]). The use case
/// gets it through `WriteCtx::derived`, whose scope forbids a calculator to read the business date.
/// So a difference that has neither a write-off nor an entry to take a date from gets `today`,
/// which the caller reads before entering the scope.
pub fn verify(tx: &mut DerivedTx<'_, '_>, org: &Id, today: NaiveDate) -> Result<VerifyReport> {
    verify_in(tx, org, today, KeyOrder::Natural)
}

/// [`verify`] with the full recalculation processing the keys dirty from one moment in `order`:
/// [`KeyOrder::Reversed`] checks that the stored cost does not depend on the order of the keys.
pub fn verify_in(
    tx: &mut DerivedTx<'_, '_>,
    org: &Id,
    today: NaiveDate,
    order: KeyOrder,
) -> Result<VerifyReport> {
    let read = tx.read();
    let layouts = Layouts::of(read.app())?;
    let before = Snapshot::load(&read, &layouts, org)?;
    let checkpoints = checkpoints::all_checkpoints(&read, &layouts, org)?;
    let mut probes: HashMap<StockKey, Vec<Moment>> = HashMap::new();
    for (key, at, _) in &checkpoints {
        probes.entry(key.clone()).or_default().push(*at);
    }
    let org = *org;
    let (after, probe_states) = tx.probe(|c| {
        let read = c.read();
        let Some(from) = store::earliest_moment(&read, &layouts, &org)? else {
            return Ok((Snapshot::default(), HashMap::new()));
        };
        let keys = checkpoints::all_keys(&read, &layouts, &org)?;
        for (recorder, line) in store::orphan_derived(&read, &org, from)? {
            c.delete_movements(&recorder, Some(line))?;
            c.delete_gl_entries(&recorder, Some(line))?;
        }
        let mut run = CostingRun::new(c, org, Mode::Full)?;
        run.set_order(order);
        run.set_probes(probes);
        for key in keys {
            run.enqueue(key, from);
        }
        run.run()?;
        let states = run.take_probe_states();
        drop(run);
        Ok((Snapshot::load(&c.read(), &layouts, &org)?, states))
    })?;

    let names = read.names();
    let mut diffs = Vec::new();
    let all: BTreeSet<(Id, i64)> = before
        .movements
        .keys()
        .chain(before.entries.keys())
        .chain(after.movements.keys())
        .chain(after.entries.keys())
        .copied()
        .collect();
    for k in all {
        let (bm, am) = (before.movements.get(&k), after.movements.get(&k));
        let (be, ae) = (before.entries.get(&k), after.entries.get(&k));
        if bm == am && be == ae {
            continue;
        }
        let sample = am.or(bm).and_then(|rows| rows.iter().find(|m| m.sign < 0));
        let sample_key = match sample {
            Some(m) => layouts.key_of(m)?,
            None => None,
        };
        let warehouse = match &sample_key {
            Some(k) => k.warehouse()?,
            None => None,
        };
        let item = sample_key.as_ref().map(|k| k.item);
        let date = match sample
            .map(|m| m.moment.date)
            .or_else(|| ae.or(be).and_then(|e| e.first()).map(|e| e.moment.date))
        {
            Some(d) => d,
            // Neither a write-off nor an entry dates it, so the business date is used.
            None => today,
        };
        let document = read
            .document_title(&k.0)?
            .unwrap_or_else(|| k.0.to_string());
        let (actual, expected) = (written_off(bm), written_off(am));
        let message = match (&actual, &expected) {
            (Some(a), Some(e)) if a.amount != e.amount || a.qty != e.qty => format!(
                "{document}, рядок {}: списано {} од. на {} грн, за повним перерахунком — {} од. на {} грн",
                k.1, a.qty, a.amount, e.qty, e.amount
            ),
            (Some(_), Some(_)) => format!(
                "{document}, рядок {}: рухи за партіями або проводка відрізняються від повного перерахунку",
                k.1
            ),
            (None, Some(e)) => format!(
                "{document}, рядок {}: собівартість не розраховано (за повним перерахунком — {} од. на {} грн)",
                k.1, e.qty, e.amount
            ),
            (Some(a), None) => format!(
                "{document}, рядок {}: зайве списання {} од. на {} грн, якого немає за повним перерахунком",
                k.1, a.qty, a.amount
            ),
            (None, None) => format!(
                "{document}, рядок {}: проводка собівартості відрізняється від повного перерахунку",
                k.1
            ),
        };
        diffs.push(CostingDiff {
            kind: CostingDiffKind::Cost.code().into(),
            doc_id: Some(k.0),
            document: Some(document),
            line_no: Some(k.1),
            date,
            warehouse,
            warehouse_name: names.opt(warehouse.map(|w| w.to_string()).as_deref()),
            item,
            item_name: names.opt(item.map(|i| i.to_string()).as_deref()),
            actual,
            expected,
            message,
        });
    }
    for (key, at, stored) in checkpoints {
        let date = at.date;
        let expected = probe_states
            .get(&(key.clone(), at))
            .cloned()
            // saturate: a checkpoint the replay never reached is the empty state: reported as a difference right below
            .unwrap_or_default();
        if expected == stored {
            continue;
        }
        let warehouse_name = place_name(&names, &key);
        let item_name = names.get(&key.item.to_string());
        diffs.push(CostingDiff {
            kind: CostingDiffKind::Checkpoint.code().into(),
            doc_id: None,
            document: None,
            line_no: None,
            date,
            warehouse: key.warehouse()?,
            warehouse_name: warehouse_name.clone(),
            item: Some(key.item),
            item_name: item_name.clone(),
            actual: Some(QtyAmount {
                qty: stored.qty(),
                amount: stored.amount(),
            }),
            expected: Some(QtyAmount {
                qty: expected.qty(),
                amount: expected.amount(),
            }),
            message: format!(
                "Контрольна точка собівартості на {} ({warehouse_name}, {item_name}) не відповідає повному перерахунку",
                kernel::format_date_ua(date)
            ),
        });
    }
    Ok(VerifyReport {
        ok: diffs.is_empty(),
        diffs,
    })
}
