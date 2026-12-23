//! The parts of the demo templates that the module writes (`engine::demo`). First, the transfer
//! between the warehouses and the stock count of `demo_trade` (the timeline is in
//! `mod-demo/src/templates/trade.rs`): they are one-off events of the story year (`Demo::once`), so
//! the parts are multi-year and a later year does not repeat them. Second, the volume layer
//! (`volume`, below): transfers between the warehouses and stock counts twice a year.

use chrono::NaiveDate;
use engine::demo::{Demo, DemoPart, id_of};
use engine::kinds::Warehouse;
use engine::prelude::*;
use engine::typed::{Kind, Ref, TableSet, TypedRow};
use serde::Serialize;

use crate::documents::inventory_count::{CountRow, InventoryCountHeader, InventoryCountTables};
use crate::documents::stock_surplus::{StockSurplusTables, SurplusLine};
use crate::documents::stock_transfer::{StockTransferHeader, StockTransferTables, TransferLine};
use crate::documents::{FILL_COUNT, InventoryCount, StockSurplus, StockTransfer, StockWriteoff};

const BOTH: [&str; 2] = ["demo_trade", "demo_trade_retail"];

/// The parameters of `doc.new` of a document of the module.
#[derive(Serialize)]
struct NewDoc {
    #[serde(rename = "type")]
    doc_type: &'static str,
    org: Id,
    #[serde(skip_serializing_if = "Option::is_none")]
    date: Option<NaiveDate>,
}

/// Parameters of a document command or save: `{"doc": …}`.
#[derive(Serialize)]
struct DocParam<'a> {
    doc: &'a Value,
}

/// A draft of `doc.new` of `doc_type`.
fn new_doc(
    demo: &mut Demo<'_, '_>,
    doc_type: &'static str,
    date: Option<NaiveDate>,
) -> Result<Value> {
    let params = serde_json::to_value(NewDoc {
        doc_type,
        org: demo.org,
        date,
    })?;
    demo.call("doc.new", params)
}

/// A command (`inventory.count.fill`) or `doc.save` over a document.
fn call_doc(demo: &mut Demo<'_, '_>, method: &str, doc: &Value) -> Result<Value> {
    let params = serde_json::to_value(DocParam { doc })?;
    demo.call(method, params)
}

/// The header of a document of a response, to write by the fields of its structure.
fn header_of(doc: &mut Value) -> Option<&mut Row> {
    doc.get_mut("header").and_then(Value::as_object_mut)
}

/// The rows of the table `table` of a document in a response.
fn rows_of<'v>(doc: &'v mut Value, table: &str) -> Option<&'v mut Vec<Value>> {
    doc.get_mut("tables")
        .and_then(|t| t.get_mut(table))
        .and_then(Value::as_array_mut)
}

/// Writes the commission of a demo document: up to three employee records working on `on`,
/// excluding the materially responsible person `mvo` (`engine::people::working_commission`).
pub(crate) fn write_commission(
    demo: &Demo<'_, '_>,
    doc: &mut Value,
    mvo: Option<Ref<engine::kinds::Employee>>,
    on: NaiveDate,
) -> Result<()> {
    let members = engine::people::working_commission(&demo.ctx.read(), &demo.org, &[], mvo, on, 3)?;
    let rows: Vec<Value> = members
        .iter()
        .map(|m| {
            let mut r = Row::new();
            engine::typed::FieldSet::write(m, &mut r);
            Value::Object(r)
        })
        .collect();
    doc["tables"][engine::people::COMMISSION_TABLE] = Value::Array(rows);
    Ok(())
}

/// The header and the tables of a new document of the structures `H`, `T`.
fn body<T: TableSet>(header: Row, tables: &T) -> Result<(Value, Value)> {
    let mut t = engine::typed::Tables::new();
    tables.write(&mut t);
    Ok((Value::Object(header), serde_json::to_value(t)?))
}

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    let april = DemoPart::month("", 70, "Квітень: переміщення між складами", transfer).multi_year();
    for template in BOTH {
        m.demo(DemoPart { template, ..april });
    }
    // Runs before the tax invoices of the month (mod-vat, 470): the shortage beyond the norms is a
    // conditional supply, and they draw up its consolidated tax invoice of type 13.
    let june = DemoPart::month("", 465, "Червень: інвентаризація", stock_count).multi_year();
    for template in BOTH {
        m.demo(DemoPart { template, ..june });
    }
    volume::register(m);
}

/// April of the story year: 100 kg of sugar moved to the second warehouse (at cost).
fn transfer(demo: &mut Demo<'_, '_>) -> Result<()> {
    if !demo.once(4) {
        return Ok(());
    }
    let date = demo.day(2)?;
    let (header, tables) = transfer_body(
        Ref::new(demo.r("wh.main")?),
        Ref::new(demo.r("wh.podil")?),
        vec![(demo.r("item.sugar")?, Qty::from_int(100))],
    )?;
    demo.post(StockTransfer::CODE, date, header, tables)?;
    Ok(())
}

/// The header and the goods of a transfer of `lines` from `from` to `to`.
fn transfer_body(
    from: Ref<Warehouse>,
    to: Ref<Warehouse>,
    lines: Vec<(Id, Qty)>,
) -> Result<(Value, Value)> {
    let f = StockTransferHeader::F;
    let mut header = Row::new();
    header.write(f.warehouse_from, from);
    header.write(f.warehouse_to, to);
    let goods = lines
        .into_iter()
        .map(|(item, qty)| TransferLine {
            item: Ref::new(item),
            qty,
            amount: None,
        })
        .collect();
    body(header, &StockTransferTables { goods })
}

/// June of the story year: a stock count of the main warehouse. It finds 5 kg of sugar short beyond
/// the norms of natural loss, with no culprits found (written off to 947 at cost 150.00; the mark
/// of the conditional supply is set automatically: 150.00 × 20 % = 30.00, Dt 947 Ct 641 and the
/// consolidated tax invoice of type 13 of 30.06), and a surplus of 2 kg of tea (Дт 281 Кт 719 at
/// 150.00 per kg).
fn stock_count(demo: &mut Demo<'_, '_>) -> Result<()> {
    if !demo.once(6) {
        return Ok(());
    }
    let date = demo.day(30)?;
    let (sugar, tea) = (demo.r("item.sugar")?, demo.r("item.tea")?);
    let mut count = new_doc(demo, InventoryCount::CODE, None)?;
    count["date"] = serde_json::to_value(date)?;
    let warehouse = demo.r("wh.main")?;
    // The employee record of the storekeeper working on the date (else another one working then),
    // not its name.
    let preferred: Vec<Id> = demo.find_ref("employee.storekeeper").into_iter().collect();
    let mvo = engine::people::working_mvo(&demo.ctx.read(), &demo.org, &preferred, date)?;
    if let Some(h) = header_of(&mut count) {
        let f = InventoryCountHeader::F;
        h.write(f.warehouse, Ref::new(warehouse));
        if let Some(mvo) = mvo {
            h.write(f.responsible, mvo);
        }
    }
    write_commission(demo, &mut count, mvo, date)?;
    let mut count = call_doc(demo, FILL_COUNT, &count)?;
    let c = CountRow::F;
    if let Some(rows) = rows_of(&mut count, InventoryCountTables::F.goods.name()) {
        for r in rows.iter_mut().filter_map(Value::as_object_mut) {
            let book = r
                .read(c.book_qty)?
                .ok_or_else(|| Error::internal("інвентаризація без облікової кількості"))?;
            let item = r.read(c.item)?.map(|i| i.id());
            if item == Some(sugar) {
                r.write(c.actual_qty, book - Qty::from_int(5));
            } else if item == Some(tea) {
                r.write(c.actual_qty, book + Qty::from_int(2));
            }
        }
    }
    let count = call_doc(demo, "doc.save", &count)?;
    let count_id = id_of(&count)?;
    let mut writeoff = demo.based_on(StockWriteoff::CODE, count_id)?;
    writeoff["date"] = serde_json::to_value(date)?;
    writeoff["comment"] =
        Value::String("Нестача понад норми природного убутку, винних не встановлено".into());
    demo.post_json(writeoff)?;
    let mut surplus = demo.based_on(StockSurplus::CODE, count_id)?;
    surplus["date"] = serde_json::to_value(date)?;
    if let Some(rows) = rows_of(&mut surplus, StockSurplusTables::F.goods.name()) {
        for r in rows.iter_mut().filter_map(Value::as_object_mut) {
            r.write(SurplusLine::F.price, Price::from_int(150));
        }
    }
    demo.post_json(surplus)?;
    Ok(())
}

/// The volume layer of the stock. On working days it transfers the volume goods (`vol.items`)
/// between the warehouses of the template (the story's main warehouse and the volume ones,
/// `wh.vol.<n>`). On the last working day of May and of November it counts the stock of every
/// warehouse that holds volume goods, with a natural loss within the norms (947, no conditional
/// supply) and a small surplus (719). Nothing is moved that is not on hand (`Demo::stock_on_hand`);
/// with no volume goods or a single warehouse nothing is done.
mod volume {
    use chrono::{Datelike, NaiveDate};
    use engine::demo::generators::calendar;
    use engine::demo::vol::{self, VolItem};
    use engine::demo::{Demo, DemoPart, DemoRng, id_of};
    use engine::prelude::*;
    use engine::typed::{Kind, Ref, TypedRow};

    use crate::documents::inventory_count::{CountRow, InventoryCountHeader, InventoryCountTables};
    use crate::documents::stock_surplus::{StockSurplusTables, SurplusLine};
    use crate::documents::stock_writeoff::{
        StockWriteoffHeader, StockWriteoffTables, WriteoffLine, WriteoffReason,
    };
    use crate::documents::{
        FILL_COUNT, InventoryCount, StockSurplus, StockTransfer, StockWriteoff,
    };

    /// The story's warehouses the volume goods may be kept in, by template.
    fn home(template: &str) -> &'static [&'static str] {
        match template {
            "demo_trade" | "demo_trade_retail" => &["wh.main"],
            "demo_production" => &["wh.raw", "wh.fg"],
            _ => &[],
        }
    }

    /// Transfers a month at the full scale (trade 6, production 8; the wholesale of the retail
    /// template is half of the trade).
    fn transfers_per_month(template: &str) -> u32 {
        match template {
            "demo_trade" => 6,
            "demo_trade_retail" => 3,
            "demo_production" => 8,
            _ => 0,
        }
    }

    /// The months of the stock counts.
    const COUNT_MONTHS: [u32; 2] = [5, 11];
    /// The most lines of a transfer.
    const MAX_LINES: usize = 6;

    const TEMPLATES: [&str; 3] = ["demo_trade", "demo_trade_retail", "demo_production"];

    pub(super) fn register(m: &mut ModuleBuilder<'_>) {
        let parts = [
            DemoPart::day("", 645, "Обсяг: переміщення між складами", transfers),
            DemoPart::day("", 646, "Обсяг: інвентаризація складів", counts),
        ];
        for part in parts {
            for template in TEMPLATES {
                m.demo(DemoPart { template, ..part });
            }
        }
    }

    /// The warehouses of the template: the story's that exist and the volume ones (`wh.vol.1`,
    /// `wh.vol.2`, …).
    fn warehouses(demo: &Demo<'_, '_>) -> (Vec<Id>, Vec<Id>) {
        let homes: Vec<Id> = home(demo.template)
            .iter()
            .filter_map(|r| demo.find_ref(r))
            .collect();
        let mut volume = Vec::new();
        let mut n = 1;
        while let Some(id) = demo.find_ref(&vol::role("wh", n)) {
            volume.push(id);
            n += 1;
        }
        (homes, volume)
    }

    fn working(d: NaiveDate) -> u32 {
        if kernel::dates::is_weekday(d) {
            1000
        } else {
            0
        }
    }

    /// The day's transfers. Each takes a route between a story warehouse and a volume one and up to
    /// six volume goods of which the source holds at least two packs, moving a tenth to three
    /// tenths of them. A route out to a volume warehouse comes first twice as often as a route
    /// back, and if the source is empty, the next route is tried. No route joins two story
    /// warehouses: the raw materials and the bread of the bakery stay apart, so nothing goes to or
    /// from its finished goods.
    fn transfers(demo: &mut Demo<'_, '_>) -> Result<()> {
        let today = demo.today_of_run();
        let per_month = demo.scaled(calendar::seasonal(
            transfers_per_month(demo.template),
            demo.month,
        ));
        let n = calendar::spread(per_month, today, working);
        if n == 0 {
            return Ok(());
        }
        let items: Vec<VolItem> = demo.vol()?;
        let (homes, volume) = warehouses(demo);
        // A route joins a volume warehouse with either a story one or another volume one. The
        // bakery's finished goods stay where they are sold from (its volume warehouse holds the raw
        // materials of the second shop).
        let fg = demo.find_ref("wh.fg");
        let homes: Vec<Id> = homes.into_iter().filter(|w| Some(*w) != fg).collect();
        let hubs: Vec<Id> = if homes.is_empty() {
            volume.iter().take(1).copied().collect()
        } else {
            homes
        };
        let spokes: Vec<Id> = volume.into_iter().filter(|w| !hubs.contains(w)).collect();
        if items.is_empty() || hubs.is_empty() || spokes.is_empty() {
            return Ok(());
        }
        let mut rng = demo.rng("inventory.transfers");
        for _ in 0..n {
            // The routes in a random order, out to a volume warehouse first twice as often; the
            // first that has goods to move.
            let mut routes: Vec<(Id, Id)> = Vec::new();
            for &hub in &hubs {
                for &spoke in &spokes {
                    routes.push((hub, spoke));
                    routes.push((spoke, hub));
                }
            }
            rng.shuffle(&mut routes);
            if rng.chance(667) {
                routes.sort_by_key(|(from, _)| !hubs.contains(from));
            }
            let mut found = None;
            for (from, to) in routes {
                let lines = lines_on_hand(demo, &mut rng, &items, from)?;
                if !lines.is_empty() {
                    found = Some((from, to, lines));
                    break;
                }
            }
            let Some((from, to, lines)) = found else {
                continue;
            };
            let (header, tables) = super::transfer_body(Ref::new(from), Ref::new(to), lines)?;
            demo.post(StockTransfer::CODE, today, header, tables)?;
        }
        Ok(())
    }

    /// Up to [`MAX_LINES`] lines of goods of which `warehouse` holds at least two packs.
    fn lines_on_hand(
        demo: &Demo<'_, '_>,
        rng: &mut DemoRng,
        items: &[VolItem],
        warehouse: Id,
    ) -> Result<Vec<(Id, Qty)>> {
        let mut lines = Vec::new();
        let mut seen: Vec<usize> = Vec::new();
        let most = u32::try_from(MAX_LINES).map_err(Error::internal)?;
        let want = usize::try_from(rng.range_u32(2, most)).map_err(Error::internal)?;
        for _ in 0..MAX_LINES * 2 {
            if lines.len() >= want {
                break;
            }
            let i = rng.index(items.len());
            if seen.contains(&i) {
                continue;
            }
            seen.push(i);
            let Some(item) = items.get(i) else {
                continue;
            };
            // The quantities in thousandths of a unit (the scale of `Qty`): whole packs.
            let pack = item.pack.to_scaled();
            if pack <= 0 {
                continue;
            }
            let on_hand = demo
                .stock_on_hand(
                    engine::typed::Ref::new(warehouse),
                    engine::typed::Ref::new(item.item),
                )?
                .to_scaled();
            let packs = on_hand.div_euclid(pack);
            if packs < 2 {
                continue;
            }
            let take = rng.range((packs / 10).max(1), (packs * 3 / 10).max(1));
            lines.push((item.item, Qty::from_scaled(pack * take)));
        }
        Ok(lines)
    }

    /// The last working day of the month of `date`.
    fn last_working_day(date: NaiveDate) -> NaiveDate {
        let mut d = Period::of(date).last_day();
        while !kernel::dates::is_weekday(d) && d.day() > 1 {
            // saturate: the loop stops at day 1, so a previous day exists
            d = d.pred_opt().unwrap_or(d);
        }
        d
    }

    /// The day's stock counts: on the last working day of May and November, one for every warehouse
    /// that holds volume goods.
    fn counts(demo: &mut Demo<'_, '_>) -> Result<()> {
        let today = demo.today_of_run();
        if !COUNT_MONTHS.contains(&demo.month) || today != last_working_day(today) {
            return Ok(());
        }
        let items: Vec<VolItem> = demo.vol()?;
        if items.is_empty() {
            return Ok(());
        }
        let (homes, volume) = warehouses(demo);
        for (n, warehouse) in homes.into_iter().chain(volume).enumerate() {
            count(demo, n, warehouse, &items)?;
        }
        Ok(())
    }

    /// A stock count of `warehouse` with the book quantities of the day: one to three volume goods
    /// are short by a few thousandths (at least one unit) and one has a surplus of a unit. Then
    /// come the write-off of the shortage and the surplus «на підставі» the count. The write-off
    /// has the reason «Природний убуток у межах норм», but the demo enterprise sets no norms of
    /// natural loss, so posting books the loss as a shortage beyond the norms (Положення № 879,
    /// розд. IV п. 4: «За відсутності норм природного убутку втрата розглядається як нестача понад
    /// норму»), to 947 «Нестачі» and 072. The mark of the VAT liabilities is taken off, because the
    /// demo layer draws up no consolidated tax invoice for the conditional supply of the last
    /// working day.
    fn count(demo: &mut Demo<'_, '_>, n: usize, warehouse: Id, items: &[VolItem]) -> Result<()> {
        let today = demo.today_of_run();
        let mut rng = demo.rng(&format!("inventory.count.{n}"));
        let mut doc = super::new_doc(demo, InventoryCount::CODE, Some(today))?;
        doc["date"] = serde_json::to_value(today)?;
        // The storekeeper while she works, else another employee working on the date (the story
        // dismisses her at the end of November).
        let preferred: Vec<Id> = demo.find_ref("employee.storekeeper").into_iter().collect();
        let storekeeper =
            engine::people::working_mvo(&demo.ctx.read(), &demo.org, &preferred, today)?;
        if let Some(h) = super::header_of(&mut doc) {
            let f = InventoryCountHeader::F;
            h.write(f.warehouse, Ref::new(warehouse));
            if let Some(mvo) = storekeeper {
                h.write(f.responsible, mvo);
            }
        }
        super::write_commission(demo, &mut doc, storekeeper, today)?;
        let mut doc = super::call_doc(demo, FILL_COUNT, &doc)?;
        let volume: Vec<Id> = items.iter().map(|i| i.item).collect();
        let c = CountRow::F;
        let Some(rows) = super::rows_of(&mut doc, InventoryCountTables::F.goods.name()) else {
            return Ok(());
        };
        // The rows of the volume goods on hand, in the order of `vol.items` (not of the ids).
        let mut candidates: Vec<(usize, usize)> = Vec::new();
        for (i, r) in rows.iter().enumerate() {
            if !book(r)?.is_some_and(|q| q >= Qty::from_int(10)) {
                continue;
            }
            let Some(id) = item_of(r)? else {
                continue;
            };
            if let Some(k) = volume.iter().position(|v| *v == id) {
                candidates.push((k, i));
            }
        }
        candidates.sort_unstable();
        let candidates: Vec<usize> = candidates.into_iter().map(|(_, i)| i).collect();
        if candidates.is_empty() {
            // No volume goods here: no count of the volume layer.
            return Ok(());
        }
        let short = usize::try_from(rng.range_u32(1, 3)).map_err(Error::internal)?;
        let mut shortages = 0;
        let mut surpluses = 0;
        for (k, i) in rng
            .permutation(candidates.len())
            .into_iter()
            .take(short + 1)
            .enumerate()
        {
            let Some(r) = candidates
                .get(i)
                .and_then(|&row| rows.get_mut(row))
                .and_then(Value::as_object_mut)
            else {
                continue;
            };
            let Some(q) = r.read(c.book_qty)? else {
                continue;
            };
            let actual = if k < short {
                shortages += 1;
                // 2–5 ‰ of the book quantity in whole units, at least one unit (the quantity
                // is in thousandths: q × ‰ / 1000 units = q_scaled × ‰ / 1 000 000)
                let loss = (q.to_scaled() * rng.range(2, 5))
                    .div_euclid(1_000_000)
                    .max(1);
                q - Qty::from_int(loss)
            } else {
                surpluses += 1;
                q + Qty::from_int(1)
            };
            r.write(c.actual_qty, actual);
        }
        let saved = super::call_doc(demo, "doc.save", &doc)?;
        let count_id = id_of(&saved)?;
        if shortages > 0 {
            let mut writeoff = demo.based_on(StockWriteoff::CODE, count_id)?;
            writeoff["date"] = serde_json::to_value(today)?;
            let l = WriteoffLine::F;
            if let Some(h) = super::header_of(&mut writeoff) {
                h.write(StockWriteoffHeader::F.reason, WriteoffReason::NaturalLoss);
            }
            if let Some(rows) = super::rows_of(&mut writeoff, StockWriteoffTables::F.goods.name()) {
                for r in rows.iter_mut().filter_map(Value::as_object_mut) {
                    // The account and the expense item of the reason (947, natural loss).
                    r.unset(l.expense);
                }
            }
            if let Some(h) = super::header_of(&mut writeoff) {
                h.insert(
                    StockWriteoffHeader::F.conditional_supply.name().to_string(),
                    Value::Bool(false),
                );
            }
            writeoff["comment"] = Value::String(
                "Природний убуток за результатами інвентаризації (норм не встановлено — нестача понад норму)"
                    .into(),
            );
            demo.post_json(writeoff)?;
        }
        if surpluses > 0 {
            let mut surplus = demo.based_on(StockSurplus::CODE, count_id)?;
            surplus["date"] = serde_json::to_value(today)?;
            if let Some(rows) = super::rows_of(&mut surplus, StockSurplusTables::F.goods.name()) {
                for r in rows.iter_mut().filter_map(Value::as_object_mut) {
                    let cost = r
                        .read(SurplusLine::F.item)?
                        .and_then(|id| items.iter().find(|i| i.item == id.id()))
                        .map(|i| i.cost);
                    if let Some(cost) = cost {
                        // The purchase cost of the volume good as its fair value per unit.
                        r.insert(
                            SurplusLine::F.price.name().to_string(),
                            serde_json::to_value(cost)?,
                        );
                    }
                }
            }
            demo.post_json(surplus)?;
        }
        Ok(())
    }

    /// The item of a count row (`None` if it is not a row or has no item).
    fn item_of(r: &Value) -> Result<Option<Id>> {
        let Some(row) = r.as_object() else {
            return Ok(None);
        };
        Ok(row.read(CountRow::F.item)?.map(|i| i.id()))
    }

    /// The book quantity of a count row (`None` if it is not a row or has no quantity).
    fn book(r: &Value) -> Result<Option<Qty>> {
        let Some(row) = r.as_object() else {
            return Ok(None);
        };
        row.read(CountRow::F.book_qty)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn the_count_is_on_the_last_working_day() {
            let d = |s: &str| NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();
            // 31.05.2025 is a Saturday, 30.11.2025 a Sunday
            assert_eq!(last_working_day(d("2025-05-03")), d("2025-05-30"));
            assert_eq!(last_working_day(d("2025-11-10")), d("2025-11-28"));
        }
    }
}
