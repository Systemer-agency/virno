//! The module's sample documents for the print samples (`ledgerd print-samples`, the server test
//! `every_print_form_prints_on_the_demo_year`). The demo year of a trading company has no
//! production, so a small production month of December is built on top of it: a division, a
//! material, a product and every document type of the module. The module registers it with
//! `print::samples::register` ([`super::register`]); the server runs it inside a savepoint that it
//! rolls back.

use engine::acc;
use std::collections::BTreeMap;

use engine::analytics::CostAddress;
use engine::core_catalogs::{
    DivisionData, DivisionKind, ItemData, ItemKind, Unit, WarehouseData, WarehouseKind,
};
use engine::kinds::{Division, Employee, ExpenseItem, Item, Warehouse};
use engine::prelude::*;
use engine::typed::{Account, FieldSet, Kind, Ref, TypedRow};
use engine::vat::VatRate;
use kernel::Exact;

use crate::documents;
use crate::documents::allocation_base_input::{
    AllocationBaseHeader, AllocationBaseRow, AllocationBaseTables, BasePurpose,
};
use crate::documents::aux_service_report::{
    AcceptorLine, AuxServiceHeader, AuxServiceTables, ConsumerAccount, ConsumerLine,
};
use crate::documents::defect_act::{DefectActHeader, DefectActTables, DefectKind, DefectSource};
use crate::documents::material_issue::{
    IssueAccount, MaterialIssueHeader, MaterialIssueLine, MaterialIssueTables,
};
use crate::documents::planned_cost_setting::{PlanRow, PlannedCostHeader, PlannedCostTables};
use crate::documents::prod_division_setup::DivisionSetupHeader;
use crate::documents::production_order::{OrderStatus, ProductionOrderHeader};
use crate::documents::production_output::{
    ProductLine, ProductionOutputHeader, ProductionOutputTables, WasteLine,
};
use crate::documents::wip_count::{Completion, WipCountHeader, WipCountTables, WipLine};
use crate::domain::calc::Capacity;
use crate::model::divisions::{CapacityMeasure, DirectBase, OutputKind, OverheadBase, WipMethod};

fn save(
    ctx: &mut WriteCtx<'_>,
    ty: &str,
    org: Id,
    date: Date,
    fill: impl FnOnce(&mut Document),
) -> Result<Id> {
    let mut doc = Document::new(ty, org, date);
    fill(&mut doc);
    let doc = ctx.recalc_document(doc)?;
    Ok(ctx.save_document(doc, true)?.id)
}

/// A quantity of a sample.
fn q(units: i64) -> Qty {
    Qty::from_int(units)
}

/// The data of an organization's sample division.
fn division_data(org: Id, kind: DivisionKind) -> Value {
    let f = DivisionData::F;
    let mut d = Row::new();
    d.write(f.org, Ref::new(org));
    d.write(f.kind, kind);
    Value::Object(d)
}

/// The data of a sample item: its kind, unit, the VAT rate and the stock account.
fn item_data(kind: ItemKind, unit: Id, stock_account: Option<Account>) -> Value {
    let f = ItemData::F;
    let mut d = Row::new();
    d.write(f.kind, kind);
    d.write(f.unit, Ref::<Unit>::new(unit));
    d.write(f.vat_rate, VatRate::Twenty);
    if let Some(a) = stock_account {
        d.write(f.stock_account, a);
    }
    Value::Object(d)
}

/// Builds and posts one document of every type of the module for an organization in December of
/// `year`, and returns them by type. It creates the catalog items it needs with the suffix
/// «(зразок)».
pub fn build_samples(
    ctx: &mut WriteCtx<'_>,
    org: Id,
    year: i32,
) -> Result<BTreeMap<&'static str, Id>> {
    let d = |day: u32| -> Result<Date> {
        Date::from_ymd_opt(year, 12, day).ok_or_else(|| Error::internal("некоректна дата зразка"))
    };
    // The people named in the documents are employee records of the demo year who work on the dates
    // of the samples. Without such a record, none is set (the form prints blank lines).
    let signer_on = |ctx: &mut WriteCtx<'_>, day: u32| -> Result<Option<Ref<Employee>>> {
        engine::people::working_signer(&ctx.read(), &org, &[], d(day)?)
    };
    let (signer3, signer18, signer20, signer31) = (
        signer_on(ctx, 3)?,
        signer_on(ctx, 18)?,
        signer_on(ctx, 20)?,
        signer_on(ctx, 31)?,
    );
    let pcs = ctx.read().require_catalog_by_code(Unit::CODE, "pcs")?.id;
    let kg = ctx.read().require_catalog_by_code(Unit::CODE, "kg")?.id;
    let shop: Ref<Division> = Ref::new(
        ctx.create_catalog_item(
            Division::CODE,
            "",
            "Цех випічки (зразок)",
            division_data(org, DivisionKind::Main),
        )?
        .id,
    );
    let boiler: Ref<Division> = Ref::new(
        ctx.create_catalog_item(
            Division::CODE,
            "",
            "Котельня (зразок)",
            division_data(org, DivisionKind::Auxiliary),
        )?
        .id,
    );
    let mut wh = Row::new();
    wh.write(WarehouseData::F.kind, WarehouseKind::Wholesale);
    let raw: Ref<Warehouse> = Ref::new(
        ctx.create_catalog_item(
            Warehouse::CODE,
            "",
            "Комора цеху (зразок)",
            Value::Object(wh),
        )?
        .id,
    );
    let mut item = |name: &str, data: Value| -> Result<Ref<Item>> {
        Ok(Ref::new(
            ctx.create_catalog_item(Item::CODE, "", name, data)?.id,
        ))
    };
    let flour = item(
        "Борошно пшеничне (зразок)",
        item_data(ItemKind::Material, kg, None),
    )?;
    let bread = item(
        "Хліб житній (зразок)",
        item_data(ItemKind::Product, pcs, None),
    )?;
    let steam = item("Пара (зразок)", item_data(ItemKind::Service, pcs, None))?;
    let scrap = item(
        "Відходи тіста (зразок)",
        item_data(
            ItemKind::Material,
            kg,
            Some(engine::acc::OTHER_MATERIALS.account()),
        ),
    )?;
    let read = ctx.read();
    let materials: Ref<ExpenseItem> = Ref::new(
        read.require_catalog_by_code(
            ExpenseItem::CODE,
            crate::model::articles::code::PRODUCTION_MATERIALS,
        )?
        .id,
    );
    let salary: Ref<ExpenseItem> = Ref::new(
        read.require_catalog_by_code(ExpenseItem::CODE, "salary")?
            .id,
    );
    let mut out = BTreeMap::new();
    out.insert(
        documents::DIVISION_SETUP,
        save(ctx, documents::DIVISION_SETUP, org, d(1)?, |doc| {
            DivisionSetupHeader {
                division: shop,
                closing_level: 2,
                warehouse: Some(raw),
                wip_method: WipMethod::PlannedCost,
                direct_base: DirectBase::DirectMaterials,
                overhead_base: OverheadBase::DirectWages,
                capacity_measure: CapacityMeasure::OutputQty,
                normal_capacity: Some(Capacity::new(Exact::from(q(1000)))),
                fixed_overhead_norm: None,
                output_kind: OutputKind::Products,
            }
            .write(&mut doc.header);
        })?,
    );
    // The opening stock of the flour: a document of the core, by its JSON.
    save(ctx, "opening_balance", org, d(1)?, |doc| {
        let opening = serde_json::json!([
            ["stock", [{"warehouse": raw, "item": flour, "qty": "500", "amount": "10000", "account": acc::RAW_MATERIALS.code()}]],
            ["accounts", [{"account": acc::SHARE_CAPITAL.code(), "cr": "10000"}]]
        ]);
        for t in opening.as_array().into_iter().flatten() {
            if let (Some(k), Some(rows)) = (t[0].as_str(), t[1].as_array()) {
                doc.tables.insert(
                    k.to_string(),
                    rows.iter().filter_map(|r| r.as_object().cloned()).collect(),
                );
            }
        }
    })?;
    out.insert(
        documents::PLANNED_COST_SETTING,
        save(ctx, documents::PLANNED_COST_SETTING, org, d(1)?, |doc| {
            PlannedCostHeader {
                basis: Some("Калькуляція на грудень".into()),
            }
            .write(&mut doc.header);
            doc.set_table(
                PlannedCostTables::F.rows,
                &[
                    PlanRow {
                        product: bread,
                        expense_item: materials,
                        amount: Price::from_scaled(105_000),
                    },
                    PlanRow {
                        product: bread,
                        expense_item: salary,
                        amount: Price::from_scaled(42_500),
                    },
                ],
            );
        })?,
    );
    let due = d(20)?;
    out.insert(
        documents::PRODUCTION_ORDER,
        save(ctx, documents::PRODUCTION_ORDER, org, d(1)?, |doc| {
            ProductionOrderHeader {
                division: shop,
                product: bread,
                qty: q(1000),
                due_date: Some(due),
                bom: None,
                status: OrderStatus::Open,
                cost_object: None,
            }
            .write(&mut doc.header);
        })?,
    );
    out.insert(
        documents::MATERIAL_ISSUE,
        save(ctx, documents::MATERIAL_ISSUE, org, d(3)?, |doc| {
            MaterialIssueHeader {
                warehouse: raw,
                division: shop,
                expense: CostAddress::new(IssueAccount::Production.account(), Default::default()),
                product: Some(bread),
                output_qty: None,
                order: None,
                requested_by: signer3,
                approved_by: signer3,
                issued_by: signer3,
                received_by: signer3,
            }
            .write(&mut doc.header);
            doc.set_table(
                MaterialIssueTables::F.materials,
                &[MaterialIssueLine {
                    item: flour,
                    requested_qty: None,
                    qty: q(300),
                    product: None,
                    expense_item: None,
                    above_norm_reason: None,
                    above_norm_note: None,
                    amount_estimate: None,
                }],
            );
        })?,
    );
    out.insert(
        documents::PRODUCTION_OUTPUT,
        save(ctx, documents::PRODUCTION_OUTPUT, org, d(18)?, |doc| {
            ProductionOutputHeader {
                division: shop,
                warehouse: Some(raw),
                shift: Some("1".into()),
                master: signer18,
                storekeeper: signer18,
                inspector: signer18,
                order: None,
                backflush: false,
                materials_warehouse: None,
            }
            .write(&mut doc.header);
            doc.set_table(
                ProductionOutputTables::F.products,
                &[ProductLine {
                    item: bread,
                    qty: q(550),
                    bom: None,
                    planned_price: None,
                    planned_amount: None,
                    by_product: false,
                    by_product_value: None,
                    main_product: None,
                }],
            );
            doc.set_table(
                ProductionOutputTables::F.waste,
                &[WasteLine {
                    item: scrap,
                    qty: q(5),
                    price: Price::from_int(2),
                    product: None,
                    amount: None,
                }],
            );
        })?,
    );
    // The consumers: the overhead of the shop (91 [division]) and the administration (92).
    let overhead = CostAddress::by_kind(
        ConsumerAccount::Overhead.account(),
        [(Division::CODE, shop.id())],
    )?;
    let admin = CostAddress::new(ConsumerAccount::Admin.account(), Default::default());
    out.insert(
        documents::AUX_SERVICE_REPORT,
        save(ctx, documents::AUX_SERVICE_REPORT, org, d(31)?, |doc| {
            AuxServiceHeader {
                aux_division: boiler,
                service: steam,
                handed_by: signer31,
            }
            .write(&mut doc.header);
            let consumer = |expense: CostAddress, qty| ConsumerLine {
                expense,
                qty,
                planned_amount: None,
            };
            if let Some(employee) = signer31 {
                doc.set_table(
                    AuxServiceTables::F.accepted_by,
                    &[AcceptorLine { employee }],
                );
            }
            doc.set_table(
                AuxServiceTables::F.consumers,
                &[
                    consumer(overhead.clone(), q(40)),
                    consumer(admin.clone(), q(10)),
                ],
            );
        })?,
    );
    // The commissions: the employee records of the organization working on the date.
    let defect_commission =
        engine::people::working_commission(&ctx.read(), &org, &[], None, d(20)?, 3)?;
    out.insert(
        documents::DEFECT_ACT,
        save(ctx, documents::DEFECT_ACT, org, d(20)?, |doc| {
            DefectActHeader {
                division: shop,
                product: bread,
                qty: q(4),
                defect_kind: DefectKind::Final,
                within_norm: true,
                source: DefectSource::Production,
                warehouse: None,
                reason: Some("Порушення режиму випікання".into()),
                customer_claim_number: None,
                customer_claim_date: None,
                conditional_supply: None,
                culpable_person: None,
                recovery_amount: None,
                supplier: None,
                claim_amount: None,
                shop_head: signer20,
            }
            .write(&mut doc.header);
            doc.set_table(DefectActTables::F.commission, &defect_commission);
        })?,
    );
    let (order_day, count_day) = (d(28)?, d(31)?);
    // The materially responsible person is an employee record of the demo year who works on the
    // date of the count; without such a record, none is set.
    let mvo: Option<Ref<Employee>> =
        engine::people::working_mvo(&ctx.read(), &org, &[], count_day)?;
    let count_commission =
        engine::people::working_commission(&ctx.read(), &org, &[], mvo, count_day, 3)?;
    out.insert(
        documents::WIP_COUNT,
        save(ctx, documents::WIP_COUNT, org, count_day, |doc| {
            WipCountHeader {
                division: shop,
                responsible: mvo,
                order_number: Some("12".into()),
                order_date: Some(order_day),
                start_date: Some(count_day),
                end_date: Some(count_day),
                conditional_supply: None,
            }
            .write(&mut doc.header);
            doc.set_table(WipCountTables::F.commission, &count_commission);
            doc.set_table(
                WipCountTables::F.items,
                &[WipLine {
                    product: bread,
                    stage: Some("Вистоювання тіста".into()),
                    book_qty: None,
                    qty: q(40),
                    deviation: None,
                    difference_amount: None,
                    shortage_account: None,
                    completion: Some(Completion::of_percent(Exact::from(q(60)))),
                    materials_amount: None,
                    planned_price: None,
                    amount: None,
                }],
            );
        })?,
    );
    out.insert(
        documents::ALLOCATION_BASE_INPUT,
        save(ctx, documents::ALLOCATION_BASE_INPUT, org, d(31)?, |doc| {
            AllocationBaseHeader {
                division: shop,
                purpose: BasePurpose::Overhead,
                unit: Some("машино-години".into()),
            }
            .write(&mut doc.header);
            doc.set_table(
                AllocationBaseTables::F.rows,
                &[AllocationBaseRow {
                    product: Some(bread),
                    value: q(120),
                }],
            );
        })?,
    );
    Ok(out)
}
