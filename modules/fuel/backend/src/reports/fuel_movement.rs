//! «Відомість руху ПММ за місцями зберігання» (`fuel.movement`): the opening balance, receipts,
//! issues and closing balance of fuel by places (fuel stores, coupons, cards, tanks) from the
//! register `stock`, with the norm and the consumption above it for tanks; the drill-down opens the
//! stock card (`engine::stock::stock_card`, the report of the module that keeps it).
//!
//! Only fuel is included: items whose stock account is 203 «Паливо» or a sub-account of it
//! (Інструкція № 291), so the total of the statement is the balance of 203 at the fuel places. The
//! spare parts, tyres and filters a carrier keeps in the same garage (207 «Запасні частини») are
//! not fuel and stay in «Залишки товарів».

use std::collections::BTreeMap;

use engine::PolicyReadExt;
use engine::acc;
use engine::accounting::reports::PeriodParams;
use engine::accounting::reports::params::read;
use engine::core_catalogs::{ItemData, STOCK_ITEM_KINDS};
use engine::kinds::{Item, Warehouse};
use engine::prelude::*;
use engine::report::period_subtitle;
use engine::stock::StockAccounts;
use engine::stock::register::StockRecord;
use engine::typed::{
    FieldSet, Kind, Ref, ReportParams, ReportRow as TypedReportRow, ReportRowValues, ResourceValue,
    TypedRow,
};

use super::fuel_waybill_journal::flow;
use super::qty;
use crate::documents::waybill::WaybillHeader;
use crate::model::catalogs::FuelPlace;
use crate::model::catalogs::warehouse::fuel_place_of;
use crate::queries::waybills::posted_waybills;

/// The parameters: the period, a place, a fuel and a kind of place.
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct FuelMovementParams {
    #[field(flatten)]
    pub period: PeriodParams,
    #[field(label = "Місце зберігання")]
    pub place: Option<Ref<Warehouse>>,
    #[field(
        label = "Пальне",
        choice(
            ChoiceParam::values(ItemData::F.kind.name(), STOCK_ITEM_KINDS)
                .soft()
                .message("«{value}» — послуга, її не обліковують на складі")
        )
    )]
    pub item: Option<Ref<Item>>,
    #[field(label = "Вид місця")]
    pub place_kind: Option<FuelPlace>,
}

/// A row of the statement: a fuel at a place.
#[derive(TypedReportRow, Debug, Clone, PartialEq)]
pub struct MovementRow {
    #[column(label = "Місце зберігання")]
    pub place: String,
    #[column(label = "Вид місця")]
    pub place_kind: FuelPlace,
    #[column(label = "Пальне")]
    pub item: String,
    // The balances are states, shown at zero too.
    #[column(label = "Залишок на початок, л", state)]
    pub open_qty: Qty,
    #[column(label = "Залишок на початок, грн", state)]
    pub open_amount: Amount,
    #[column(label = "Надійшло, л")]
    pub in_qty: Option<Qty>,
    #[column(label = "Надійшло, грн")]
    pub in_amount: Option<Amount>,
    #[column(label = "Витрачено, л")]
    pub out_qty: Option<Qty>,
    #[column(label = "Витрачено, грн")]
    pub out_amount: Option<Amount>,
    #[column(label = "Залишок на кінець, л", state)]
    pub close_qty: Qty,
    #[column(label = "Залишок на кінець, грн", state)]
    pub close_amount: Amount,
    #[column(label = "За нормою, л")]
    pub norm_qty: Option<Qty>,
    #[column(label = "Перевитрата, л")]
    pub over_norm_qty: Option<Qty>,
}

/// The movement of a fuel at a place in the period.
#[derive(Debug, Clone, Copy, Default)]
struct Line {
    open_qty: Qty,
    open_amount: Amount,
    in_qty: Qty,
    in_amount: Amount,
    out_qty: Qty,
    out_amount: Amount,
}

/// A flow cell of an amount: zero is left blank.
fn flow_amount(a: Amount) -> Option<Amount> {
    (!a.is_zero()).then_some(a)
}

/// Whether the items of the stock register are fuel: their stock account under the policy at the
/// end of the period is 203 «Паливо» or below it (the item's own `stockAccount`, or the account of
/// its kind — `engine::stock::item_accounts`).
struct FuelItems<'c, 'a> {
    ctx: &'c ReadCtx<'a>,
    chart: engine::Chart,
    accounts: StockAccounts,
    known: BTreeMap<String, bool>,
}

impl<'c, 'a> FuelItems<'c, 'a> {
    fn new(ctx: &'c ReadCtx<'a>, org: &Id, date: Date) -> Result<Self> {
        Ok(FuelItems {
            ctx,
            chart: ctx.chart()?,
            accounts: StockAccounts::new(ctx.policy(org, date)?),
            known: BTreeMap::new(),
        })
    }

    fn is_fuel(&mut self, item: &str) -> Result<bool> {
        if let Some(f) = self.known.get(item) {
            return Ok(*f);
        }
        // The item of the register `stock` is the id of a catalog item. Another value is damaged
        // data, which is reported rather than dropped from the statement.
        let id = item.parse::<Id>().map_err(|e| {
            Error::internal(format!(
                "регістр залишків: номенклатура «{item}» не є посиланням ({e})"
            ))
        })?;
        let account = self.accounts.of(self.ctx, &id)?;
        let fuel = self.chart.is_under(&account, acc::FUEL.code());
        self.known.insert(item.to_string(), fuel);
        Ok(fuel)
    }
}

/// «Відомість руху ПММ за місцями зберігання».
pub struct FuelMovement;

impl Report for FuelMovement {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of("fuel.movement", "Відомість руху ПММ за місцями зберігання")
            .params(FuelMovementParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p: FuelMovementParams = read(params)?;
        let org = p.period.org();
        let (from, to) = p.period.range()?;
        let place = p.place.map(|r| r.id());
        let item = p.item.map(|r| r.id());
        let mut places: BTreeMap<String, (String, FuelPlace)> = BTreeMap::new();
        // Warehouses are not organization-scoped (a catalog of the tenant).
        for w in ctx.catalog_items(Warehouse::CODE, None)? {
            let Some(k) = fuel_place_of(&w)? else {
                continue;
            };
            if p.place_kind.is_some_and(|want| want != k) || place.is_some_and(|p| p != w.id) {
                continue;
            }
            places.insert(w.id.to_string(), (w.name.clone(), k));
        }
        let s = StockRecord::F;
        let (warehouse, item_dim) = (s.warehouse.name(), s.item.name());
        let filter = DimFilter::new().eq_opt(item_dim, item);
        let open = ctx.balance(
            StockRecord::CODE,
            &org,
            MomentBound::start_of_day(from),
            &filter,
            &[warehouse, item_dim],
        )?;
        let turns = ctx.turnovers(
            StockRecord::CODE,
            &org,
            from,
            to,
            &filter,
            &[warehouse, item_dim],
            Periodicity::None,
        )?;
        let mut fuel = FuelItems::new(ctx, &org, to)?;
        let q_of = |row: &RegRow| <Qty as ResourceValue>::get(row, s.qty.name());
        let a_of = |row: &RegRow| <Amount as ResourceValue>::get(row, s.amount.name());
        // (place name, item name, place id, item id) → the movement
        let mut lines: BTreeMap<(String, String, String, String), Line> = BTreeMap::new();
        let names = ctx.names();
        let key_of = |wh: &str, it: &str| -> Option<(String, String, String, String)> {
            let (pname, _) = places.get(wh)?;
            Some((
                engine::catalog::uk_sort_key(pname),
                names.sort_key(it),
                wh.to_string(),
                it.to_string(),
            ))
        };
        for row in &open {
            let (Some(wh), Some(it)) = (row.dim(warehouse), row.dim(item_dim)) else {
                continue;
            };
            if !fuel.is_fuel(it)? {
                continue;
            }
            if let Some(k) = key_of(wh, it) {
                let l = lines.entry(k).or_default();
                l.open_qty += q_of(row)?;
                l.open_amount += a_of(row)?;
            }
        }
        for t in &turns {
            let (Some(wh), Some(it)) = (t.dim(warehouse), t.dim(item_dim)) else {
                continue;
            };
            if !fuel.is_fuel(it)? {
                continue;
            }
            if let Some(k) = key_of(wh, it) {
                let l = lines.entry(k).or_default();
                l.in_qty += q_of(&t.receipt)?;
                l.in_amount += a_of(&t.receipt)?;
                l.out_qty += q_of(&t.expense)?;
                l.out_amount += a_of(&t.expense)?;
            }
        }
        // Norm and above the norm of the tanks: from the waybills of the period.
        let mut tank_norm: BTreeMap<String, (Qty, Qty)> = BTreeMap::new();
        for w in posted_waybills(ctx, &org, from, Some(to), None)? {
            let h = WaybillHeader::read_draft(&w.header).strict()?;
            if let Some(t) = w.header.read(WaybillHeader::F.tank)? {
                let e = tank_norm.entry(t.id().to_string()).or_default();
                e.0 += qty(h.norm_qty);
                e.1 += qty(h.over_norm_qty);
            }
        }
        let mut r = ReportResult::new(
            "Відомість руху ПММ за місцями зберігання",
            period_subtitle(from, to),
            MovementRow::columns(),
        );
        let f = MovementRow::F;
        let mut totals = [Amount::ZERO; 4];
        for ((_, _, wh, it), l) in lines {
            let close_q = l.open_qty + l.in_qty - l.out_qty;
            let close_a = l.open_amount + l.in_amount - l.out_amount;
            if [l.open_qty, l.in_qty, l.out_qty, close_q]
                .iter()
                .all(|q| q.is_zero())
                && [l.open_amount, close_a].iter().all(|a| a.is_zero())
            {
                continue;
            }
            let Some((pname, pkind)) = places.get(&wh).cloned() else {
                continue;
            };
            let (norm, over) = match pkind {
                // saturate: a key without movements has a zero balance
                FuelPlace::Tank => tank_norm.get(&wh).copied().unwrap_or_default(),
                FuelPlace::Store | FuelPlace::Coupons | FuelPlace::Card => (Qty::ZERO, Qty::ZERO),
            };
            let row = MovementRow {
                place: pname,
                place_kind: pkind,
                item: names.get(&it),
                open_qty: l.open_qty,
                open_amount: l.open_amount,
                in_qty: flow(l.in_qty),
                in_amount: flow_amount(l.in_amount),
                out_qty: flow(l.out_qty),
                out_amount: flow_amount(l.out_amount),
                close_qty: close_q,
                close_amount: close_a,
                norm_qty: flow(norm),
                over_norm_qty: flow(over),
            };
            // Links the row to the card of the fuel at the place: the report of the module that
            // keeps it.
            let mut out = ReportRow::of(0, &row);
            if let Some(drill) = engine::stock::stock_card(ctx.app(), &org, from, to, &wh, &it) {
                out = out.drill_cells(&[f.place.name(), f.in_qty.name(), f.out_qty.name()], &drill);
            }
            r.rows.push(out);
            totals[0] += l.open_amount;
            totals[1] += l.in_amount;
            totals[2] += l.out_amount;
            totals[3] += close_a;
        }
        r.totals.write(f.open_amount, totals[0]);
        r.totals.write(f.in_amount, totals[1]);
        r.totals.write(f.out_amount, totals[2]);
        r.totals.write(f.close_amount, totals[3]);
        Ok(r)
    }
}
