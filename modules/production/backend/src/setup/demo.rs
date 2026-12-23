//! The part of the demo template `demo_production` that the module writes (`engine::demo`): the
//! division settings of the bakery, the specifications and the planned cost, the requisitions of
//! flour and the outputs of every month (the timeline and the numbers are in
//! `mod-demo/src/templates/production.rs`).
//!
//! The story's months are all alike, so its parts repeat in every year of a volume database
//! (`multi_year`); they stay at the end of the month in `order`, after the flour of the 3rd,
//! whichever way the trade part runs it.
//!
//! **The volume layer** bakes the volume products of the second production division in two shifts
//! each working day:
//!
//! * setup ([`volume_setup`]): the division settings of the volume division (the first
//!   `division.vol.<n>` of kind `MAIN`), a specification per volume product (`vol.items` whose card
//!   is a `PRODUCT`; the materials are the `MATERIAL` cards, the main one from the first group of
//!   materials, one or two from the next, a package per piece when a group is counted in pieces)
//!   and the planned cost of every product by the costing articles;
//! * every day ([`volume_day`]): on the 1st of a quarter, the planned cost is revised from the
//!   specifications at the last costs of the materials; on a working day, `spread(44 × scale)`
//!   batches, each a requisition of the materials of one shift's products by the specifications and
//!   the production report of the shift into the finished goods warehouse `wh.fg`; on the last
//!   working day of a month, a defect act of a few pieces within the norms.
//!
//! A batch never issues more than the materials on hand (`demo.stock_on_hand` on the raw warehouses
//! `wh.vol.<n>` and `wh.raw`): it is cut to what the stock allows and skipped when nothing is left.
//! Without the purchases of the trade part, the bakery stops when the opening stock is used up.
//! Without volume products or without the volume division, nothing is baked.

use chrono::Datelike;
use engine::analytics::CostAddress;
use engine::core_catalogs::{DivisionData, DivisionKind, ItemData, Unit};
use engine::demo::generators::calendar;
use engine::demo::vol::{self, MaterialDemand, VolItem};
use engine::demo::{Demo, DemoPart};
use engine::kinds::{Division, Employee, ExpenseItem, Item};
use engine::prelude::*;
use engine::typed::{Body, Kind, Ref, TableId, TypedRow};
use kernel::Exact;
use serde::{Deserialize, Serialize};

use crate::documents::defect_act::{DefectAct, DefectActHeader as Da, DefectKind, DefectSource};
use crate::documents::material_issue::{
    IssueAccount, MaterialIssue, MaterialIssueHeader as Mi, MaterialIssueLine as MiLine,
    MaterialIssueTables,
};
use crate::documents::planned_cost_setting::from_bom::planned_from_bom;
use crate::documents::planned_cost_setting::{
    PlanRow, PlannedCostHeader, PlannedCostSetting, PlannedCostTables,
};
use crate::documents::prod_division_setup::{DivisionSetup, DivisionSetupHeader as Ds};
use crate::documents::production_output::{
    ProductLine, ProductionOutput, ProductionOutputHeader as Po, ProductionOutputTables,
};
use crate::domain::calc::Capacity;
use crate::model::catalogs::prod_bom::{Bom, BomData, BomMaterialRow, MATERIALS};
use crate::model::divisions::{CapacityMeasure, DirectBase, OutputKind, OverheadBase, WipMethod};
use crate::usecases::FILL_BY_SPEC;

const T: &str = "demo_production";

/// Output of a half-month, pcs: bread and long loaves.
const BREAD_HALF: i64 = 4000;
const LOAF_HALF: i64 = 2500;
/// The month's output that the requisitions are for, in pieces.
const BREAD_MONTH: i64 = 8000;
const LOAF_MONTH: i64 = 5000;
/// Normal capacity of the bakery a month, pcs: 13 000 / 16 250 = 80 %.
const NORMAL_CAPACITY: u32 = 16250;
/// The flour the requisitions of a month take, kg (after the story year they wait for it).
const FLOUR_MONTH: i64 = 6000;

/// The table «Матеріали» of a specification (an array in the card `prod_bom.data`).
const BOM_MATERIALS: TableId<BomMaterialRow> = TableId::new(MATERIALS, || "Матеріали");

/// A price of a literal of the template (`"8.00"`).
fn price(text: &str) -> Result<Price> {
    text.parse::<Price>()
        .map_err(|e| Error::internal(format!("демо-шаблон {T}: ціна «{text}»: {e}")))
}

/// The params `{doc}` of `production.materials.fill`: the draft document to fill.
#[derive(Serialize)]
struct FillParams {
    doc: Draft,
}

/// A draft document of [`FillParams`].
#[derive(Serialize)]
struct Draft {
    #[serde(rename = "type")]
    doc_type: &'static str,
    org: Id,
    date: Date,
    header: Value,
    tables: Value,
}

/// The demo user of the module's own role «Бухгалтер з виробництва» (`engine::demo::people`). The
/// demo users of the core's roles come from `mod-demo`, and the user of a module's role comes from
/// the module that owns it, so `mod-demo` names no code of a module's role. Password `demo`.
pub const PEOPLE: &[engine::demo::DemoPerson] = &[engine::demo::DemoPerson::own(
    "Тарас Пекарчук",
    "Бухгалтер з виробництва",
    &crate::sections::ACCOUNTANT,
)];

fn people(demo: &mut Demo<'_, '_>) -> Result<()> {
    demo.people(PEOPLE)
}

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    // The module works for the demo organization by the flag «Виробництво» of its card
    // (`hasProduction`, mod-demo/src/templates/production.rs), not by an option of the policy.
    m.demo(DemoPart::setup(
        T,
        991,
        "Демо-людина ролі «Бухгалтер з виробництва» (пароль demo)",
        people,
    ))
    .demo(DemoPart::setup(
        T,
        30,
        "Налаштування цеху, специфікації, планова собівартість",
        bakery,
    ))
    .demo(
        DemoPart::setup(
            T,
            58,
            "Обсяг: налаштування цеху № 2, специфікації і планова собівартість продукції",
            volume_setup,
        )
        .volume(),
    )
    .demo(DemoPart::day(
        T,
        250,
        "Обсяг: вимоги на матеріали і випуск змін, планова собівартість щокварталу, акт про брак",
        volume_day,
    ))
    .demo(DemoPart::month(T, 20, "Вимоги на борошно за специфікаціями", requisitions).multi_year())
    .demo(DemoPart::month(T, 100, "Випуск першої половини місяця", |d| output(d, 14)).multi_year())
    .demo(DemoPart::month(T, 160, "Випуск другої половини місяця", |d| output(d, 27)).multi_year());
}

/// The bakery: level 2, no work in progress (the dough is baked the same day), the direct wages
/// without a product allocated by the direct materials, the overhead by the direct wages, the
/// normal capacity in pieces. The specifications (норми витрат, МР 373 п. 528): 50 kg of flour per
/// 100 loaves of bread, 40 kg per 100 long loaves. The planned cost of a piece is by costing
/// articles (НП(С)БО 9 п. 21; МР 2 п. 2.20).
fn bakery(demo: &mut Demo<'_, '_>) -> Result<()> {
    let org = demo.org;
    let shop = demo.r("division.shop")?;
    let (flour, bread, loaf) = (
        demo.r("item.flour")?,
        demo.r("item.bread")?,
        demo.r("item.loaf")?,
    );
    // Dates the year's settings at the start of accounting, for a database that starts accounting
    // on 1 July.
    let date = match demo.accounting_start()? {
        Some(start) => start,
        None => demo.date(1, 1)?,
    };
    let setup = Body::new()
        .set(Ds::F.division, Ref::new(shop))
        .set(Ds::F.closing_level, 2)
        .set(Ds::F.wip_method, WipMethod::None)
        .set(Ds::F.direct_base, DirectBase::DirectMaterials)
        .set(Ds::F.overhead_base, OverheadBase::DirectWages)
        .set(Ds::F.capacity_measure, CapacityMeasure::OutputQty)
        .set(
            Ds::F.normal_capacity,
            Capacity::new(Exact::new(Decimal::from(NORMAL_CAPACITY))),
        )
        .set(Ds::F.output_kind, OutputKind::Products);
    demo.post(DivisionSetup::CODE, date, setup.into(), Body::new().into())?;
    let materials = demo.by_code(ExpenseItem::CODE, "production_materials")?;
    for (product, name, qty) in [
        (bread, "Хліб «Український» — рецептура 2024", 50),
        (loaf, "Батон «Нарізний» — рецептура 2024", 40),
    ] {
        let m = BomMaterialRow::F;
        let card = Body::new()
            .set(BomData::F.org, Ref::new(org))
            .set(BomData::F.product, Ref::new(product))
            .number(BomData::F.qty_base, Qty::from_int(100))
            .set(BomData::F.is_default, true)
            .table(
                BOM_MATERIALS,
                [Body::new()
                    .set(m.item, Ref::new(flour))
                    .set(m.qty, Qty::from_int(qty))
                    .set(m.expense_item, Ref::new(materials))],
            );
        demo.catalog(Bom::CODE, name, card.into())?;
    }
    let mut rows = Vec::new();
    for (item, plan) in [
        (
            bread,
            [
                ("production_materials", "8.00"),
                ("salary", "5.30"),
                ("esv", "1.20"),
                ("overhead_variable", "2.00"),
                ("overhead_fixed", "2.50"),
            ],
        ),
        (
            loaf,
            [
                ("production_materials", "6.40"),
                ("salary", "4.30"),
                ("esv", "0.95"),
                ("overhead_variable", "1.60"),
                ("overhead_fixed", "2.10"),
            ],
        ),
    ] {
        for (code, amount) in plan {
            let article = demo.by_code(ExpenseItem::CODE, code)?;
            rows.push(
                Body::new()
                    .set(PlanRow::F.product, Ref::new(item))
                    .set(PlanRow::F.expense_item, Ref::new(article))
                    .set(PlanRow::F.amount, price(amount)?),
            );
        }
    }
    let tables = Body::new().table(PlannedCostTables::F.rows, rows);
    demo.post(
        PlannedCostSetting::CODE,
        date,
        Body::new().into(),
        tables.into(),
    )?;
    Ok(())
}

/// On the 4th, the requisitions by the specifications: 4 000 kg for 8 000 loaves of bread, 2 000 kg
/// for 5 000 long loaves (Дт 23 Кт 201 64 000.00 and 32 000.00). After the story year, only if the
/// month's flour is there (bought by the trade part on the 3rd).
fn requisitions(demo: &mut Demo<'_, '_>) -> Result<()> {
    let (raw, shop) = (demo.r("wh.raw")?, demo.r("division.shop")?);
    let (bread, loaf) = (demo.r("item.bread")?, demo.r("item.loaf")?);
    if demo.year != demo.story_year() {
        let flour = demo.r("item.flour")?;
        if demo.stock_on_hand(engine::typed::Ref::new(raw), engine::typed::Ref::new(flour))?
            < Qty::from_int(FLOUR_MONTH)
        {
            return Ok(());
        }
    }
    // The shop foreman requests and receives the flour, and the director approves the issue. Both
    // are employee records of the template, not texts.
    let master: Ref<Employee> = Ref::new(demo.r("employee.master")?);
    let director: Ref<Employee> = Ref::new(demo.r("employee.director")?);
    let d4 = demo.day(4)?;
    for (product, qty) in [(bread, BREAD_MONTH), (loaf, LOAF_MONTH)] {
        let header = Body::new()
            .set(Mi::F.warehouse, Ref::new(raw))
            .set(Mi::F.division, Ref::new(shop))
            .set(Mi::F.product, Ref::new(product))
            .set(Mi::F.output_qty, Qty::from_int(qty))
            .set(Mi::F.requested_by, master)
            .set(Mi::F.approved_by, director)
            .set(Mi::F.received_by, master);
        let params = FillParams {
            doc: Draft {
                doc_type: MaterialIssue::CODE,
                org: demo.org,
                date: d4,
                header: header.into(),
                tables: Body::new().into(),
            },
        };
        let filled = demo.call(FILL_BY_SPEC, serde_json::to_value(params)?)?;
        demo.post_json(filled)?;
    }
    Ok(())
}

/// A production report of half a month at the planned cost: the 14th and the 27th.
fn output(demo: &mut Demo<'_, '_>, day: u32) -> Result<()> {
    let (shop, fg) = (demo.r("division.shop")?, demo.r("wh.fg")?);
    let (bread, loaf) = (demo.r("item.bread")?, demo.r("item.loaf")?);
    // The shop foreman is an employee record of the template, not a text.
    let master: Ref<Employee> = Ref::new(demo.r("employee.master")?);
    let date = demo.day(day)?;
    let header = Body::new()
        .set(Po::F.division, Ref::new(shop))
        .set(Po::F.warehouse, Ref::new(fg))
        .set(Po::F.master, master);
    let line = |item: Id, qty: i64| {
        Body::new()
            .set(ProductLine::F.item, Ref::new(item))
            .set(ProductLine::F.qty, Qty::from_int(qty))
    };
    let tables = Body::new().table(
        ProductionOutputTables::F.products,
        [line(bread, BREAD_HALF), line(loaf, LOAF_HALF)],
    );
    demo.post(ProductionOutput::CODE, date, header.into(), tables.into())?;
    Ok(())
}

// ---- the volume layer ------------------------------------------------------------------------

/// The plan of the volume bakery in the session (written by the setup, read every day).
const PLAN: &str = "production.vol.plan";
/// The number of batches baked so far: the shift of the next batch is its parity.
const BATCHES: &str = "production.vol.batches";
/// The products baked in the current month: `{period, items}` (the defect act takes one of them).
const BAKED: &str = "production.vol.baked";

/// Batches (a requisition and a production report each) a month at the full scale: two shifts
/// a working day (44 outputs and 44 requisitions a month).
const BATCHES_PER_MONTH: u32 = 44;
/// Pieces of all the shift's products that a batch bakes (before the day's ±10 %): about 130 000
/// pieces a month at the full scale, a revenue of about 3 млн грн.
const PIECES_PER_BATCH: u32 = 3000;
/// The least a product's share of a batch is, pcs.
const MIN_PIECES: u32 = 50;
/// Pieces are baked in trays of ten.
const TRAY: u32 = 10;
/// The materials' share of a product's cost, ‰ (the rest: wages, ЄСВ, overhead).
const MATERIALS_SHARE: u32 = 450;
/// The share of the main material (flour) in a product's materials, ‰; the rest goes to the other
/// materials.
const MAIN_SHARE: u32 = 750;
/// The planned articles other than the materials, ‰ of the planned materials.
const PLAN_ARTICLES: [(&str, u32); 4] = [
    ("salary", 450),
    ("esv", 99),
    ("overhead_variable", 200),
    ("overhead_fixed", 250),
];
/// Normal capacity of the volume division, ‰ of its planned output (НП(С)БО 16 п. 16).
const CAPACITY_SHARE: u32 = 1100;

/// The plan of the volume bakery.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Plan {
    division: Id,
    /// The finished goods warehouse.
    fg: Id,
    /// The raw warehouses the materials are issued from, in the order they are tried.
    raw: Vec<Id>,
    products: Vec<Product>,
}

/// A volume product of the plan.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Product {
    item: Id,
    /// The shift that bakes it: 0 or 1.
    shift: u32,
    /// Pieces of a batch.
    pieces: u32,
    /// The specification's norms per 100 pieces.
    norms: Vec<Basis>,
}

/// A material of a specification: the norm per 100 pieces and the material's cost at the start.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Basis {
    item: Id,
    qty: Qty,
    cost: Amount,
}

/// The products baked in the running month.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Baked {
    period: String,
    items: Vec<(Id, Qty)>,
}

/// `value × per_mille / 1000`.
fn per_mille(value: Decimal, per_mille: u32) -> Decimal {
    value * Decimal::from(per_mille) / Decimal::from(1000)
}

/// The kind (`GOODS`, `MATERIAL`, `PRODUCT`, …) and the unit code of an item card.
fn kind_and_unit(
    demo: &Demo<'_, '_>,
    item: Id,
) -> Result<(Option<engine::core_catalogs::ItemKind>, String)> {
    let card = demo.ctx.catalog_item_of(Item::CODE, &item)?;
    let unit = match card.data.read(ItemData::F.unit)? {
        Some(u) => demo.ctx.catalog_item_of(Unit::CODE, &u.id())?.code,
        None => String::new(),
    };
    let kind = card.data.read(ItemData::F.kind)?;
    Ok((kind, unit))
}

/// The first volume division of kind `MAIN`: the production division of the volume layer.
fn volume_division(demo: &Demo<'_, '_>) -> Result<Option<Id>> {
    for n in 1.. {
        let Some(id) = demo.find_ref(&vol::role("division", n)) else {
            return Ok(None);
        };
        if demo
            .ctx
            .catalog_item_of(Division::CODE, &id)?
            .data_draft::<DivisionData>()
            .strict()?
            .kind
            == Some(DivisionKind::Main)
        {
            return Ok(Some(id));
        }
    }
    Ok(None)
}

/// The volume raw warehouses (`wh.vol.<n>`) and the story's raw warehouse.
fn raw_warehouses(demo: &Demo<'_, '_>) -> Vec<Id> {
    let mut out: Vec<Id> = (1..)
        .map_while(|n| demo.find_ref(&vol::role("wh", n)))
        .collect();
    out.extend(demo.find_ref("wh.raw"));
    out
}

/// The volume setup: the settings of the volume division and the specifications and planned cost of
/// the volume products (see the module documentation). Does nothing without volume products,
/// materials or the volume division.
fn volume_setup(demo: &mut Demo<'_, '_>) -> Result<()> {
    let items: Vec<VolItem> = demo.vol()?;
    let (Some(division), Some(fg)) = (volume_division(demo)?, demo.find_ref("wh.fg")) else {
        return Ok(());
    };
    // The materials by group in the order of the list, the products.
    let mut groups: Vec<(String, bool, Vec<&VolItem>)> = Vec::new();
    let mut products: Vec<&VolItem> = Vec::new();
    for item in &items {
        let (kind, unit) = kind_and_unit(demo, item.item)?;
        match kind {
            Some(engine::core_catalogs::ItemKind::Product) => products.push(item),
            Some(engine::core_catalogs::ItemKind::Material) => {
                match groups.iter_mut().find(|g| g.0 == item.group) {
                    Some(g) => g.2.push(item),
                    None => groups.push((item.group.clone(), unit == "pcs", vec![item])),
                }
            }
            _ => {}
        }
    }
    let weighed: Vec<&(String, bool, Vec<&VolItem>)> = groups.iter().filter(|g| !g.1).collect();
    let packages = groups.iter().find(|g| g.1).map(|g| &g.2);
    if products.is_empty() || weighed.is_empty() {
        return Ok(());
    }
    let mut rng = demo.rng("production.specifications");
    let org = demo.org;
    let materials = demo.by_code(ExpenseItem::CODE, "production_materials")?;
    let start = demo.plan().start.first_day();
    let mut plan = Plan {
        division,
        fg,
        raw: raw_warehouses(demo),
        products: Vec::new(),
    };
    let hundred = Decimal::from(100);
    for (i, p) in products.iter().enumerate() {
        let budget = per_mille(p.cost.decimal(), MATERIALS_SHARE);
        let mut norms = Vec::new();
        let mut rest = budget;
        if let Some(pack) = packages.and_then(|g| rng.pick(g)) {
            // one package a piece
            norms.push(Basis {
                item: pack.item,
                qty: Qty::new(hundred),
                cost: pack.cost,
            });
            rest -= pack.cost.decimal();
        }
        let rest = rest.max(per_mille(budget, 300));
        let main = weighed[0].2[rng.index(weighed[0].2.len())];
        let mut chosen: Vec<(&VolItem, Decimal)> = vec![(main, per_mille(rest, MAIN_SHARE))];
        if let Some(other) = weighed.get(1) {
            let n = rng
                .range_u32(1, 2)
                // saturate: demo database: the generator's own value, not an accounting fact
                .min(u32::try_from(other.2.len()).unwrap_or(1));
            let mut picks = rng.permutation(other.2.len());
            picks.truncate(usize::try_from(n).map_err(Error::internal)?);
            let share = (rest - chosen[0].1) / Decimal::from(n.max(1));
            for k in picks {
                chosen.push((other.2[k], share));
            }
        } else {
            chosen[0].1 = rest;
        }
        for (m, money) in chosen {
            if !m.cost.is_positive() {
                continue;
            }
            // The norm per 100 pieces: the money of the material over its unit cost.
            let qty = Qty::new((money * hundred / m.cost.decimal()).max(Decimal::new(1, 3)));
            norms.push(Basis {
                item: m.item,
                qty,
                cost: m.cost,
            });
        }
        let name = demo.ctx.catalog_item_of(Item::CODE, &p.item)?.name;
        let year = start.year();
        let m = BomMaterialRow::F;
        let card = Body::new()
            .set(BomData::F.org, Ref::new(org))
            .set(BomData::F.product, Ref::new(p.item))
            .number(BomData::F.qty_base, Qty::from_int(100))
            .set(BomData::F.is_default, true)
            .set(BomData::F.valid_from, start)
            .table(
                BOM_MATERIALS,
                norms.iter().map(|n| {
                    Body::new()
                        .set(m.item, Ref::new(n.item))
                        .set(m.qty, n.qty)
                        .set(m.expense_item, Ref::new(materials))
                }),
            );
        demo.catalog(
            Bom::CODE,
            &format!("{name} — рецептура {year}"),
            card.into(),
        )?;
        plan.products.push(Product {
            item: p.item,
            // saturate: demo database: the generator's own value, not an accounting fact
            shift: u32::try_from(i % 2).unwrap_or(0),
            pieces: 0,
            norms,
        });
    }
    // The pieces of a batch: the products of a shift share it by their weights in the sales.
    for shift in 0..2 {
        let weights: Vec<(usize, u32)> = plan
            .products
            .iter()
            .enumerate()
            .filter(|(_, p)| p.shift == shift)
            .map(|(i, p)| {
                let w = items
                    .iter()
                    .find(|v| v.item == p.item)
                    // saturate: demo database: the generator's own value, not an accounting fact
                    .map_or(1, |v| v.weight.max(1));
                (i, w)
            })
            .collect();
        let all: u64 = weights.iter().map(|(_, w)| u64::from(*w)).sum();
        for (i, w) in weights {
            let share = u64::from(PIECES_PER_BATCH) * u64::from(w) / all.max(1);
            let trays = (share / u64::from(TRAY)).max(u64::from(MIN_PIECES / TRAY));
            // saturate: demo database: the generator's own value, not an accounting fact
            plan.products[i].pieces = u32::try_from(trays).unwrap_or(1) * TRAY;
        }
    }
    let month_output: u32 =
        plan.products.iter().map(|p| p.pieces).sum::<u32>() * demo.scaled(BATCHES_PER_MONTH) / 2;
    let normal = per_mille(Decimal::from(month_output), CAPACITY_SHARE)
        .round_dp_with_strategy(0, kernel::ROUNDING);
    let setup = Body::new()
        .set(Ds::F.division, Ref::new(division))
        .set(Ds::F.closing_level, 2)
        .set(Ds::F.wip_method, WipMethod::None)
        .set(Ds::F.direct_base, DirectBase::DirectMaterials)
        .set(Ds::F.overhead_base, OverheadBase::DirectCosts)
        .set(Ds::F.capacity_measure, CapacityMeasure::OutputQty)
        .set(Ds::F.normal_capacity, Capacity::new(Exact::new(normal)))
        .set(Ds::F.output_kind, OutputKind::Products);
    demo.post(DivisionSetup::CODE, start, setup.into(), Body::new().into())?;
    // Collects how much of each material the month's batches consume, for the purchases.
    let mut demand: Vec<MaterialDemand> = Vec::new();
    let half = Decimal::from(demo.scaled(BATCHES_PER_MONTH)) / Decimal::TWO;
    for p in &plan.products {
        for n in &p.norms {
            let qty = Decimal::from(p.pieces) * half * n.qty.decimal() / hundred;
            match demand.iter_mut().find(|d| d.item == n.item) {
                Some(d) => d.qty = Qty::new(d.qty.decimal() + qty),
                None => demand.push(MaterialDemand {
                    item: n.item,
                    qty: Qty::new(qty),
                }),
            }
        }
    }
    demo.vol_set(&demand)?;
    let rows = planned_rows(demo, &plan, start, false)?;
    let header = Body::new().set(
        PlannedCostHeader::F.basis,
        "Планова калькуляція продукції цеху № 2".to_string(),
    );
    let tables = Body::new().table(PlannedCostTables::F.rows, rows);
    demo.post(
        PlannedCostSetting::CODE,
        start,
        header.into(),
        tables.into(),
    )?;
    demo.put(PLAN, &plan)
}

/// The rows of a planned cost setting of the volume products on `date`: the materials by the
/// specification, at the last costs of the materials in stock (`by_stock`, the quarterly revision)
/// or at their costs at the start, and the other articles as shares of the materials.
fn planned_rows(demo: &Demo<'_, '_>, plan: &Plan, date: Date, by_stock: bool) -> Result<Vec<Body>> {
    let hundred = Decimal::from(100);
    let mut articles = Vec::new();
    for (code, share) in PLAN_ARTICLES {
        articles.push((demo.by_code(ExpenseItem::CODE, code)?, share));
    }
    let materials_article = demo.by_code(ExpenseItem::CODE, "production_materials")?;
    let mut rows = Vec::new();
    for p in &plan.products {
        let own: Decimal = p
            .norms
            .iter()
            .map(|n| n.qty.decimal() * n.cost.decimal() / hundred)
            .sum();
        let materials = if by_stock {
            match planned_from_bom(
                &demo.ctx.read(),
                &demo.org,
                engine::typed::Ref::new(p.item),
                date,
            ) {
                Ok(f) if f.missing.is_empty() && !f.rows.is_empty() => {
                    f.rows.iter().map(|r| r.amount.decimal()).sum()
                }
                _ => own,
            }
        } else {
            own
        };
        let materials = materials.round_dp_with_strategy(2, kernel::ROUNDING);
        let row = |article: Id, amount: Price| {
            Body::new()
                .set(PlanRow::F.product, Ref::new(p.item))
                .set(PlanRow::F.expense_item, Ref::new(article))
                .set(PlanRow::F.amount, amount)
        };
        rows.push(row(materials_article, Price::new(materials)));
        for (article, share) in &articles {
            rows.push(row(
                *article,
                Price::new(
                    per_mille(materials, *share).round_dp_with_strategy(2, kernel::ROUNDING),
                ),
            ));
        }
    }
    Ok(rows)
}

/// Whether `date` is the last working day of its month.
fn last_working_day(date: Date) -> bool {
    let last = Period::of(date).last_day();
    kernel::dates::is_weekday(date)
        && date
            .iter_days()
            .skip(1)
            .take_while(|d| *d <= last)
            .all(|d| !kernel::dates::is_weekday(d))
}

/// A working day weighs 1 000, a day off nothing.
fn working(date: Date) -> u32 {
    if kernel::dates::is_weekday(date) {
        1000
    } else {
        0
    }
}

/// The volume bakery of a day (see the module documentation).
fn volume_day(demo: &mut Demo<'_, '_>) -> Result<()> {
    let Some(plan) = demo.get(PLAN).cloned() else {
        return Ok(());
    };
    let plan: Plan = serde_json::from_value(plan)
        .map_err(|e| Error::internal(format!("демо-шаблон {T}: план цеху № 2: {e}")))?;
    let today = demo.today_of_run();
    if today.day() == 1 && today.month() % 3 == 1 && today > demo.plan().start.first_day() {
        let rows = planned_rows(demo, &plan, today, true)?;
        let header = Body::new().set(
            PlannedCostHeader::F.basis,
            format!(
                "Перегляд планової калькуляції на {} квартал {} року",
                today.month() / 3 + 1,
                today.year()
            ),
        );
        let tables = Body::new().table(PlannedCostTables::F.rows, rows);
        demo.post(
            PlannedCostSetting::CODE,
            today,
            header.into(),
            tables.into(),
        )?;
    }
    let n = calendar::spread(demo.scaled(BATCHES_PER_MONTH), today, working);
    for k in 0..n {
        let done: u32 = demo
            .get(BATCHES)
            .and_then(Value::as_u64)
            // saturate: demo database: the generator's own value, not an accounting fact
            .map_or(0, |v| u32::try_from(v).unwrap_or(0));
        batch(demo, &plan, done % 2, k)?;
        demo.put(BATCHES, done + 1)?;
    }
    if last_working_day(today) {
        defect(demo, &plan, today)?;
    }
    Ok(())
}

/// A batch of a shift: the requisition of its materials and the production report, cut to the
/// materials on hand.
fn batch(demo: &mut Demo<'_, '_>, plan: &Plan, shift: u32, k: u32) -> Result<()> {
    let today = demo.today_of_run();
    let mut rng = demo.rng(&format!("production.batch.{k}"));
    let hundred = Decimal::from(100);
    let mut pieces: Vec<(usize, Decimal)> = plan
        .products
        .iter()
        .enumerate()
        .filter(|(_, p)| p.shift == shift)
        .map(|(i, p)| {
            let trays = p.pieces / TRAY * rng.range_u32(900, 1100) / 1000;
            (i, Decimal::from(trays.max(1) * TRAY))
        })
        .collect();
    // Computes how much of each material the batch needs and finds which warehouse holds it.
    let need = |pieces: &[(usize, Decimal)]| {
        let mut need: Vec<(Id, Decimal)> = Vec::new();
        for (i, q) in pieces {
            for n in &plan.products[*i].norms {
                let x = *q * n.qty.decimal() / hundred;
                match need.iter_mut().find(|(m, _)| *m == n.item) {
                    Some(e) => e.1 += x,
                    None => need.push((n.item, x)),
                }
            }
        }
        need
    };
    let mut place: Vec<(Id, Id, Decimal)> = Vec::new(); // material, warehouse, on hand
    for (m, _) in need(&pieces) {
        let mut best: Option<(Id, Decimal)> = None;
        for wh in &plan.raw {
            let on_hand = demo
                .stock_on_hand(engine::typed::Ref::new(*wh), engine::typed::Ref::new(m))?
                .decimal();
            if best.is_none_or(|(_, b)| on_hand > b) {
                best = Some((*wh, on_hand));
            }
        }
        if let Some((wh, on_hand)) = best {
            place.push((m, wh, on_hand));
        }
    }
    // Cut the batch to the scarcest material (with a margin for the rounding of the rows).
    let mut factor = Decimal::ONE;
    for (m, x) in need(&pieces) {
        let on_hand = place
            .iter()
            .find(|p| p.0 == m)
            // saturate: demo database: the generator's own value, not an accounting fact
            .map_or(Decimal::ZERO, |p| p.2);
        if x > Decimal::ZERO {
            factor = factor.min(on_hand * Decimal::new(99, 2) / x);
        }
    }
    if factor < Decimal::ONE {
        for (_, q) in &mut pieces {
            let trays = (*q * factor / Decimal::from(TRAY)).floor();
            *q = trays * Decimal::from(TRAY);
        }
        pieces.retain(|(_, q)| *q > Decimal::ZERO);
    }
    if pieces.is_empty() {
        return Ok(());
    }
    let materials = demo.by_code(ExpenseItem::CODE, "production_materials")?;
    // The requisitions: one per warehouse the materials lie in.
    let mut by_wh: Vec<(Id, Vec<Body>)> = Vec::new();
    for (i, q) in &pieces {
        let product = &plan.products[*i];
        for n in &product.norms {
            let qty = (*q * n.qty.decimal() / hundred)
                .round_dp_with_strategy(3, rust_decimal::RoundingStrategy::ToZero);
            if qty <= Decimal::ZERO {
                continue;
            }
            let Some(wh) = place.iter().find(|p| p.0 == n.item).map(|p| p.1) else {
                continue;
            };
            let row = Body::new()
                .set(MiLine::F.item, Ref::new(n.item))
                .set(MiLine::F.qty, Qty::new(qty))
                .set(MiLine::F.product, Ref::new(product.item))
                .set(MiLine::F.expense_item, Ref::new(materials));
            match by_wh.iter_mut().find(|(w, _)| *w == wh) {
                Some(e) => e.1.push(row),
                None => by_wh.push((wh, vec![row])),
            }
        }
    }
    let shift_no = (shift + 1).to_string();
    for (wh, rows) in by_wh {
        let header = Body::new()
            .set(Mi::F.warehouse, Ref::new(wh))
            .set(Mi::F.division, Ref::new(plan.division))
            .set(
                Mi::F.expense,
                CostAddress::new(IssueAccount::Production.account(), Default::default()),
            );
        let tables = Body::new().table(MaterialIssueTables::F.materials, rows);
        demo.post(MaterialIssue::CODE, today, header.into(), tables.into())?;
    }
    let rows = pieces.iter().map(|(i, q)| {
        Body::new()
            .set(ProductLine::F.item, Ref::new(plan.products[*i].item))
            .set(ProductLine::F.qty, Qty::new(*q))
    });
    let header = Body::new()
        .set(Po::F.division, Ref::new(plan.division))
        .set(Po::F.warehouse, Ref::new(plan.fg))
        .set(Po::F.shift, shift_no);
    let tables = Body::new().table(ProductionOutputTables::F.products, rows);
    demo.post(ProductionOutput::CODE, today, header.into(), tables.into())?;
    // What the month has baked, for the defect act.
    let period = Period::of(today).to_string();
    let mut baked: Baked = demo
        .get(BAKED)
        .cloned()
        // saturate: demo database: the generator's own value, not an accounting fact
        .and_then(|v| serde_json::from_value(v).ok())
        // saturate: demo database: the generator's own value, not an accounting fact
        .unwrap_or_default();
    if baked.period != period {
        baked = Baked {
            period,
            items: Vec::new(),
        };
    }
    for (i, q) in &pieces {
        let item = plan.products[*i].item;
        match baked.items.iter_mut().find(|(x, _)| *x == item) {
            Some(e) => e.1 = Qty::new(e.1.decimal() + *q),
            None => baked.items.push((item, Qty::new(*q))),
        }
    }
    demo.put(BAKED, &baked)
}

/// The defect act of the month: a few pieces of a product baked this month, found in the shop,
/// a final defect within the norms (Дт 24 Кт 23 at the planned cost; the closing writes it off
/// to the cost of the product, НП(С)БО 16 п. 11).
fn defect(demo: &mut Demo<'_, '_>, plan: &Plan, today: Date) -> Result<()> {
    let Some(baked) = demo
        .get(BAKED)
        .cloned()
        // saturate: demo database: the generator's own value, not an accounting fact
        .and_then(|v| serde_json::from_value::<Baked>(v).ok())
        .filter(|b| b.period == Period::of(today).to_string() && !b.items.is_empty())
    else {
        return Ok(());
    };
    let mut rng = demo.rng("production.defect");
    let (item, baked_qty) = baked.items[rng.index(baked.items.len())];
    let pieces =
        Decimal::from(rng.range_u32(5, 25)).min((baked_qty.decimal() / Decimal::from(50)).floor());
    if pieces <= Decimal::ZERO {
        return Ok(());
    }
    let reasons = [
        "Деформація виробів під час випікання",
        "Підгоряння нижньої скоринки",
        "Невідповідність маси виробу",
        "Тріщини і підриви скоринки",
    ];
    let reason = reasons[rng.index(reasons.len())];
    let header = Body::new()
        .set(Da::F.division, Ref::new(plan.division))
        .set(Da::F.product, Ref::new(item))
        .set(Da::F.qty, Qty::new(pieces))
        .set(Da::F.defect_kind, DefectKind::Final)
        .set(Da::F.within_norm, true)
        .set(Da::F.source, DefectSource::Production)
        .set(Da::F.reason, reason.to_string());
    demo.post(DefectAct::CODE, today, header.into(), Body::new().into())?;
    Ok(())
}
