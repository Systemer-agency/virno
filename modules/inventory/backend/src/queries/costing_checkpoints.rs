//! Checkpoints of the calculator `inventory.costing` (the state of a key just before a moment),
//! kept in the module's own table `drv_inventory_cost_checkpoints` (`model/schema.rs`). Also the
//! keys the calculator values: those in the core's valuation storage (`engine::stock::store`) and
//! those that have checkpoints.

use chrono::NaiveDate;
use engine::prelude::*;
use engine::stock::Loc;
use engine::stock::store::{self, Layouts};
use rusqlite::{OptionalExtension, params};

use crate::domain::costing::state::CostState;
use crate::domain::costing::{STOCK, StockKey};

/// A key's place as the checkpoints store it (`drv_inventory_cost_checkpoints.warehouse`): for
/// `stock`, the warehouse as it is (so `stock` checkpoints keep their format); for another valued
/// register, the register and the stored location
/// (`consignment.stock_at_agents:["…","…","COMMISSION"]`).
pub fn place_key(key: &StockKey) -> String {
    if key.is_stock() {
        key.location.encode()
    } else {
        format!("{}:{}", key.register, key.location.encode())
    }
}

/// The register and the location of a stored place ([`place_key`]).
fn place_of(layouts: &Layouts, place: &str) -> Option<(&'static str, Loc)> {
    if let Some((register, location)) = place.split_once(':')
        && let Ok(layout) = layouts.get(register)
    {
        return Some((layout.register, Loc::decode(location)));
    }
    Some((STOCK, Loc::decode(place)))
}

fn parse_state(s: &str) -> Result<CostState> {
    serde_json::from_str(s)
        .map_err(|e| Error::internal(format!("пошкоджена контрольна точка собівартості: {e}")))
}

/// Returns every key of an organization (across all valued registers) that has movements, costing
/// requests or checkpoints, in key order.
pub fn all_keys(ctx: &ReadCtx<'_>, layouts: &Layouts, org: &Id) -> Result<Vec<StockKey>> {
    let mut out = store::keys(ctx, layouts, org)?;
    let mut stmt = ctx.own_tables().prepare_cached(
        "SELECT DISTINCT warehouse, item FROM drv_inventory_cost_checkpoints WHERE org_id = ?1",
    )?;
    let rows = stmt.query_map(params![org], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    })?;
    for row in rows {
        let (place, item) = row?;
        if let (Some(key), Ok(item)) = (place_of(layouts, &place), Id::parse(&item)) {
            out.insert(StockKey::at(key.0, key.1, item));
        }
    }
    Ok(out.into_iter().collect())
}

/// The latest checkpoint of a key at or before `at`: the state just before its moment.
pub fn checkpoint_at_or_before(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    key: &StockKey,
    at: Moment,
) -> Result<Option<(Moment, CostState)>> {
    let row: Option<(NaiveDate, i64, String)> = ctx
        .own_tables()
        .prepare_cached(
            "SELECT date, seq, state FROM drv_inventory_cost_checkpoints
             WHERE org_id = ?1 AND warehouse = ?2 AND item = ?3 AND (date, seq) <= (?4, ?5)
             ORDER BY date DESC, seq DESC LIMIT 1",
        )?
        .query_row(
            params![org, place_key(key), key.item, at.date, at.seq],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    match row {
        Some((d, seq, s)) => Ok(Some((Moment::new(d, seq), parse_state(&s)?))),
        None => Ok(None),
    }
}

/// Deletes checkpoints of a key after `after` (all of them for `None`). A checkpoint exactly at
/// `after` is the state before it and stays valid.
pub fn delete_checkpoints_after(
    tx: &mut DerivedTx<'_, '_>,
    org: &Id,
    key: &StockKey,
    after: Option<Moment>,
) -> Result<()> {
    let place = place_key(key);
    tx.write_own_derived(crate::model::schema::COST_CHECKPOINTS, |own| match after {
        Some(m) => own.execute(
            "DELETE FROM drv_inventory_cost_checkpoints
             WHERE org_id = ?1 AND warehouse = ?2 AND item = ?3 AND (date, seq) > (?4, ?5)",
            params![org, place, key.item, m.date, m.seq],
        ),
        None => own.execute(
            "DELETE FROM drv_inventory_cost_checkpoints
             WHERE org_id = ?1 AND warehouse = ?2 AND item = ?3",
            params![org, place, key.item],
        ),
    })?;
    Ok(())
}

pub fn save_checkpoint(
    tx: &mut DerivedTx<'_, '_>,
    org: &Id,
    key: &StockKey,
    at: Moment,
    state: &CostState,
) -> Result<()> {
    let state = serde_json::to_string(state)?;
    tx.write_own_derived(crate::model::schema::COST_CHECKPOINTS, |own| {
        own.execute(
            "INSERT INTO drv_inventory_cost_checkpoints(org_id, warehouse, item, date, seq, state)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT (org_id, warehouse, item, date, seq) DO UPDATE SET state = excluded.state",
            params![org, place_key(key), key.item, at.date, at.seq, state],
        )
    })?;
    Ok(())
}

/// All checkpoints of an organization.
pub fn all_checkpoints(
    ctx: &ReadCtx<'_>,
    layouts: &Layouts,
    org: &Id,
) -> Result<Vec<(StockKey, Moment, CostState)>> {
    let mut stmt = ctx.own_tables().prepare_cached(
        "SELECT warehouse, item, date, seq, state FROM drv_inventory_cost_checkpoints
         WHERE org_id = ?1 ORDER BY warehouse, item, date, seq",
    )?;
    let rows = stmt.query_map([org], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, Id>(1)?,
            Moment::new(r.get(2)?, r.get(3)?),
            r.get::<_, String>(4)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (place, i, m, s) = row?;
        if let Some((register, location)) = place_of(layouts, &place) {
            out.push((StockKey::at(register, location, i), m, parse_state(&s)?));
        }
    }
    Ok(out)
}
