//! The complete example module of the engine guide. Keep the guide and this file in
//! sync: everything shown in the guide is compiled and tested here.

use engine::document::Phase;
use engine::prelude::*;
use engine::report::{Params, params_object, period_params, period_subtitle, std_params};
use engine::testing::TestFields;
use engine::testing::{TestApp, amount, date};
use pretty_assertions::assert_eq;

// ---- 1. Own tables: declared with their columns, the DDL comes from the declaration -------

/// The notes table (declared by the module that creates it). Its reference to the documents is
/// declared too: the core checks the foreign key's parent row for a statement on the module's own
/// tables, and reads a core table only through a declared reference.
const NOTES: engine::storage::Table = engine::table! {
    tier: Primary, owner: shop, entity: notes,
    columns: {
        doc_id: Text [pk references(pri_core_documents(id))],
        note: Text,
    },
};

/// The module's tables and its single migration, whose DDL is generated from the declarations (a
/// product module uses `Migration::base("<module>_e9_001", SNAPSHOT, TABLES, "")`; this test module
/// is not in the schema snapshot, so its text is generated here).
const TABLES: &[engine::storage::Table] = &[NOTES];
static MIGRATIONS: std::sync::LazyLock<Vec<Migration>> =
    std::sync::LazyLock::new(|| vec![engine::testing::generated_migration("shop_e9_001", TABLES)]);

// ---- 2. Catalog type with validation --------------------------------------------------------

struct Courier;

impl CatalogType for Courier {
    fn meta(&self) -> CatalogTypeMeta {
        CatalogTypeMeta::new("shop_courier", "Кур'єр", "Кур'єри").fields(vec![
            FieldMeta::string("phone", "Телефон").required(),
            FieldMeta::amount("rate", "Тариф за доставку"),
        ])
    }

    fn check(
        &self,
        _r: &dyn engine::BoundedReads,
        item: &CatalogItem,
        phase: Phase,
        out: &mut CardChecks,
    ) -> Result<()> {
        match phase {
            Phase::Commit => {}
            Phase::Edit | Phase::Withdraw => return Ok(()),
        }
        if !item.data.get_str("phone").unwrap().starts_with('+') {
            out.error(FieldError::new(
                "data.phone",
                "Телефон має бути у форматі +380…",
            ));
        }
        Ok(())
    }
}

// ---- 3. Register ----------------------------------------------------------------------------

fn deliveries_register() -> RegisterDef {
    RegisterDef::turnover("shop_deliveries", "Доставки")
        .dim("courier", "Кур'єр", Some("shop_courier"))
        .resource("count", "Кількість доставок", ResourceKind::Int)
        .resource("amount", "Сума", ResourceKind::Amount)
}

// ---- 4. Document type -----------------------------------------------------------------------

/// «Доставка»: header courier + counterparty, rows of parcels with price.
/// Posting: Dt 93 (expense item "delivery") Ct 685 (courier as counterparty) + register.
struct Delivery;

impl DocumentType for Delivery {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of("shop_delivery", "Доставка", "Доставки")
            .number_prefix("ДС-")
            // The registers the posting moves (`engine.movement_register_granted`).
            .moves(&["shop_deliveries"])
            .field(FieldMeta::reference("courier", "Кур'єр", "shop_courier").required())
            .field(
                FieldMeta::reference("counterparty", "Контрагент (перевізник)", "counterparty")
                    .required(),
            )
            .table(TableMeta::new(
                "parcels",
                "Посилки",
                vec![
                    FieldMeta::string("label", "Опис").required(),
                    FieldMeta::qty("qty", "Кількість").required(),
                    FieldMeta::price("price", "Ціна").required(),
                    FieldMeta::amount("amount", "Сума").read_only(),
                ],
            ))
    }

    fn new_draft(
        &self,
        ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
        _based_on: Option<&Document>,
    ) -> Result<()> {
        // Default courier: the first one in the catalog.
        if let Some(c) = ctx.catalog_items_page("shop_courier", None)?.first() {
            doc.header.put("courier", c.id);
        }
        Ok(())
    }

    fn fill(&self, _r: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let mut total = Amount::ZERO;
        for row in doc.rows_mut("parcels") {
            let sum = row.get_price("price")? * row.get_qty("qty")?;
            row.put("amount", sum);
            total += sum;
        }
        doc.totals.put("total", total);
        Ok(())
    }

    fn check(
        &self,
        _r: &dyn engine::BoundedReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        match phase {
            Phase::Commit => {}
            Phase::Edit | Phase::Withdraw => return Ok(()),
        }
        if doc.rows("parcels").is_empty() {
            out.error(FieldError::new("parcels", "Додайте хоча б одну посилку"));
        }
        for (i, row) in doc.rows("parcels").iter().enumerate() {
            if !row.get_qty("qty")?.is_positive() {
                out.error(FieldError::new(
                    format!("parcels[{i}].qty"),
                    format!(
                        "Посилки, рядок {}: кількість має бути більшою за нуль",
                        i + 1
                    ),
                ));
            }
        }
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let courier = doc.header.req_id("courier", "Кур'єр")?;
        let carrier = doc.header.req_id("counterparty", "Контрагент")?;
        let total = doc.totals.get_amount("total")?;
        let expense_item = ctx.require_catalog_by_code("expense_item", "delivery")?;
        let mut set = MovementSet::new();
        set.entry(
            GlEntry::new("93", "685", total)
                .dr_subs([expense_item.id])
                .cr_subs([carrier])
                .content(format!("Доставка {}", doc.number)),
        );
        set.movement(
            RegMovement::receipt("shop_deliveries")
                .dim("courier", courier)
                .int("count", doc.rows("parcels").len() as i64)
                .amount("amount", total),
        );
        Ok(set)
    }
}

// ---- 5. Calculator --------------------------------------------------------------------------

/// Keeps a bonus of 1% of each delivery in the register `shop_bonus` (derived movements).
struct CourierBonus;

impl Calculator for CourierBonus {
    fn code(&self) -> &str {
        "shop_bonus"
    }

    fn watches(&self) -> &[&str] {
        &["shop_deliveries"]
    }

    fn writes(&self) -> Writes {
        // What it writes: the write API refuses anything else.
        Writes {
            registers: &["shop_bonus"],
            ..Writes::NOTHING
        }
    }

    fn recalc(
        &self,
        tx: &mut DerivedTx<'_, '_>,
        org: &Id,
        keys: &[DimKey],
        from: Moment,
    ) -> Result<()> {
        for key in keys {
            let Some(courier) = key.dim(0) else { continue };
            let filter = DimFilter::new().eq("courier", courier);
            let after = MomentBound::Before(from);
            // 1) remove the key's own derived movements starting at `from`
            for m in tx.movements(
                &MovementQuery::new("shop_bonus", *org)
                    .filter(filter.clone())
                    .after(after),
            )? {
                tx.delete_movements(&m.recorder_id, Some(m.line_no))?;
            }
            // 2) rebuild them from the primary movements
            for m in tx.movements(
                &MovementQuery::new("shop_deliveries", *org)
                    .filter(filter)
                    .after(after),
            )? {
                let bonus = m.row.amount("amount")?.mul_dec(Decimal::new(1, 2));
                let rec = m.recorder();
                let mv = RegMovement::receipt("shop_bonus")
                    .dim("courier", courier)
                    .amount("amount", bonus)
                    .line(m.line_no);
                tx.insert_movement(&rec, &mv)?;
            }
        }
        Ok(())
    }
}

// ---- 6. Closing step ------------------------------------------------------------------------

struct DeliveryCheck;

impl ClosingStep for DeliveryCheck {
    fn version(&self) -> u32 {
        1
    }
    fn code(&self) -> &str {
        "shop_delivery_check"
    }
    fn label(&self) -> &str {
        "Перевірка доставок"
    }
    fn order(&self) -> u32 {
        // Unique in the full application: 43 and 45 are taken.
        44
    }
    fn scope(&self) -> StepScope {
        StepScope::EveryMonth
    }

    fn run(&self, cx: &mut StepCtx<'_, '_>, org: &Id, period: Period) -> Result<StepOutcome> {
        let drafts = cx.all_documents(&DocFilter {
            org: Some(*org),
            types: Some(vec!["shop_delivery".into()]),
            from: Some(period.first_day()),
            to: Some(period.last_day()),
            status: Some(DocStatus::Draft),
            ..Default::default()
        })?;
        let mut out = StepOutcome::default();
        for d in drafts {
            out.diagnostics.push(
                engine::testing::diagnostic_with(
                    engine::Severity::Warning,
                    "delivery_not_posted",
                    format!("Доставка {} не проведена", d.number),
                    "Документ збережено як чернетку",
                    "Відкрийте документ і проведіть його",
                )
                .link(Link::Document { id: d.id }),
            );
        }
        if out.diagnostics.is_empty() {
            out.skipped = true;
        }
        Ok(out)
    }
}

// ---- 7. Report with drill-down ---------------------------------------------------------------

struct DeliveriesReport;

impl Report for DeliveriesReport {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of("shop_deliveries", "Доставки за кур'єрами").params(period_params())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p = params_object(params)?;
        let org = Params(&p).org()?;
        let (from, to) = Params(&p).range()?;
        let rows = ctx.turnovers(
            "shop_deliveries",
            &org,
            from,
            to,
            &DimFilter::new(),
            &["courier"],
            engine::Periodicity::None,
        )?;
        let names = ctx.names();
        let mut result = ReportResult::new(
            "Доставки за кур'єрами",
            period_subtitle(from, to),
            vec![
                Column::new("courier", "Кур'єр", "string"),
                Column::new("count", "Доставок", "int"),
                Column::new("amount", "Сума", "amount"),
            ],
        );
        let mut total = Amount::ZERO;
        for r in rows {
            let amount = r.receipt.amount("amount")?;
            total += amount;
            let drill = Drill::report(
                "account_card",
                std_params(&org, from, to, json!({"account": "685"})),
            );
            result.rows.push(
                ReportRow::new(0)
                    .cell("courier", names.opt(r.dim("courier")))
                    .cell("count", r.receipt.int("count")?)
                    .amount("amount", amount)
                    .drill("amount", drill),
            );
        }
        result.totals.put("amount", total);
        Ok(result)
    }
}

// ---- 8. RPC method --------------------------------------------------------------------------

engine::input! {
    #[derive(Debug)]
    pub struct SetNoteInput {
        docId: ["required", "uuid"],
        note: ["required", "string"],
    }
}

/// `shop.setNote {docId, note}` adds a note to a document. A thin use case: LIVR checks the params
/// (1001, with every field error together), and the domain function does the work.
pub struct SetNote;

impl Command for SetNote {
    const EFFECT: WriteEffect = WriteEffect::Data;
    const DRY_RUN: engine::usecase::DryRun = engine::usecase::DryRun::Person;
    const NAME: &'static str = "shop.setNote";
    const DESCRIPTION: &'static str = "Примітка до документа";
    const ACCESS: engine::usecase::Access = engine::usecase::Access::Public;
    const LABELS: &'static [(&'static str, &'static str)] = &[("note", "Примітка")];
    // The method is a setting in the journal of changes.
    const AUDIT_KIND: Option<engine::audit::AuditKind> = Some(engine::audit::AuditKind::Settings);
    type Input = SetNoteInput;
    /// The receipt of what the call wrote: nothing to report beyond «done».
    type Output = ();

    /// The answer, read after the commit.
    fn respond(&self, _done: &(), _ctx: &dyn engine::InteractiveReads) -> Result<Value> {
        Ok(json!({"ok": true}))
    }

    fn execute(&self, input: SetNoteInput, ctx: &mut WriteCtx<'_>) -> Result<()> {
        set_note(ctx, &input.doc_id, &input.note)
    }
}

/// Domain code of the note (in a module: `notes.rs`, not the use case file).
fn set_note(ctx: &mut WriteCtx<'_>, doc_id: &Id, note: &str) -> Result<()> {
    let doc = ctx.document(doc_id)?;
    if note.trim().is_empty() {
        return Err(Error::field("note", "Примітка не може бути порожньою"));
    }
    // The module's own table is written through the core (`write_own`), which applies the
    // closed-period lock and marks the change from the document's date.
    ctx.write_own(
        NOTES,
        Some(&doc.org),
        engine::prelude::ChangeFrom::Date(doc.date),
        |own| {
            own.execute(
                "INSERT INTO pri_shop_notes(doc_id, note) VALUES (?1, ?2)
                 ON CONFLICT(doc_id) DO UPDATE SET note = excluded.note",
                rusqlite::params![doc.id, note.trim()],
            )
        },
    )?;
    ctx.notify(engine::audit::AuditEntity::Document, doc.id, "CHANGED");
    Ok(())
}

// ---- 9. The module ---------------------------------------------------------------------------

pub struct ShopModule;

impl Module for ShopModule {
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new("shop", "Магазин (приклад)")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
            .of_tests()
    }
    /// Everything through the verbs of the builder: the module is the owner of what it declares
    /// without naming itself.
    fn register(&self, m: &mut engine::ModuleBuilder<'_>) {
        m.tables(TABLES);
        m.migrations(&MIGRATIONS);
        m.catalog(Courier);
        m.register(deliveries_register());
        m.register(
            RegisterDef::balance("shop_bonus", "Бонуси кур'єрів")
                .dim("courier", "Кур'єр", Some("shop_courier"))
                .resource("amount", "Сума", ResourceKind::Amount),
        );
        m.document(Delivery);
        m.calculator(CourierBonus);
        m.closing_step(DeliveryCheck);
        m.report(DeliveriesReport);
        m.usecase(SetNote);
        m.seed(engine::app::Seed::run("shop.couriers", |ctx| {
            ctx.create_catalog_item(
                "shop_courier",
                "C1",
                "Нова пошта",
                json!({"phone": "+380441234567", "rate": "70"}),
            )?;
            Ok(())
        }));
    }
}

// ---- 10. Tests with TestApp ------------------------------------------------------------------

fn app() -> TestApp {
    TestApp::builder().module(ShopModule).build()
}

#[test]
fn delivery_document_end_to_end() {
    let mut t = app();
    let org = t.org("ТОВ «Магазин»");
    let carrier = t.counterparty("ТОВ «Перевізник»");
    let mut doc = t.ok("doc.new", json!({"type": "shop_delivery", "org": org}));
    assert_eq!(
        doc["header"]["courier$"], "Нова пошта",
        "seeded courier is the default"
    );
    doc["date"] = json!("2026-03-10");
    doc["header"]["counterparty"] = json!(carrier);
    doc["tables"]["parcels"] = json!([
        {"label": "Коробка", "qty": "2", "price": "75.50"},
        {"label": "Конверт", "qty": "1", "price": "40"}
    ]);
    let saved = t.save_doc(doc, true);
    // 2 × 75.50 + 1 × 40.00 = 191.00
    assert_eq!(saved["totals"]["total"], "191.00");
    assert_eq!(saved["tables"]["parcels"][0]["amount"], "151.00");
    assert_eq!(saved["number"], "ДС-000001");
    let id = Id::parse(saved["id"].as_str().unwrap()).unwrap();
    assert_eq!(
        t.entry_triples(id),
        vec![("93".into(), "685".into(), amount("191.00"))]
    );
    // Bonus 1% = 1.91 (derived movement of the calculator).
    let bonus = t.read(|ctx| {
        ctx.balance_total(
            "shop_bonus",
            &org,
            MomentBound::end_of_day(date("2026-03-31")),
            &DimFilter::new(),
        )
    });
    assert_eq!(bonus.amount("amount").unwrap(), amount("1.91"));
    // report with drill-down
    let r = t.report(
        "shop_deliveries",
        json!({"org": org, "from": "2026-03-01", "to": "2026-03-31"}),
    );
    assert_eq!(r.rows[0].cells["courier"], "Нова пошта");
    assert_eq!(r.rows[0].cells["count"], 2);
    assert_eq!(r.total("amount"), amount("191.00"));
    assert!(
        matches!(&r.rows[0].drill["amount"], Drill::Report { code, .. } if code == "account_card")
    );
    // module RPC method
    assert_eq!(
        t.ok("shop.setNote", json!({"docId": id, "note": "Крихке"})),
        json!({"ok": true})
    );
    let err = t.err("shop.setNote", json!({"docId": id, "note": " "}));
    assert_eq!(err.data["messages"][0]["field"], "note");
    // Invalid params give 1001 with all field errors together (the use case's LIVR schema).
    let err = t.err("shop.setNote", json!({"docId": "x"}));
    assert_eq!(err.code, 1001);
    let fields: Vec<&str> = err.data["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["field"].as_str().unwrap())
        .collect();
    assert_eq!(fields, vec!["docId", "note"]);
    assert_eq!(
        err.data["messages"][1]["message"],
        "Не заповнено поле «Примітка»"
    );
    // Unposting removes primary and derived movements.
    t.ok("doc.unpost", json!({"id": id}));
    let bonus = t.read(|ctx| {
        ctx.balance_total(
            "shop_bonus",
            &org,
            MomentBound::end_of_day(date("2026-03-31")),
            &DimFilter::new(),
        )
    });
    assert_eq!(bonus.amount("amount").unwrap(), Amount::ZERO);
}

#[test]
fn validation_and_closing_step() {
    let mut t = app();
    let org = t.org("ТОВ «Магазин»");
    let carrier = t.counterparty("Перевізник");
    let courier = t.by_code("shop_courier", "C1");
    let doc = t.doc_json(
        "shop_delivery",
        org,
        "2026-03-12",
        json!({"courier": courier, "counterparty": carrier}),
        json!({"parcels": [{"label": "Пусто", "qty": "0", "price": "1"}]}),
    );
    let err = t.err("doc.save", json!({"doc": doc.clone(), "post": true}));
    assert_eq!(err.data["messages"][0]["field"], "parcels[0].qty");
    let draft = t.save_doc(doc, false);
    let outcome = t.write(|ctx| {
        let steps = ctx.app().closing_steps().to_vec();
        let step = steps
            .iter()
            .find(|s| s.code() == "shop_delivery_check")
            .unwrap();
        engine::testing::run_closing_step(ctx, step.as_ref(), &org, "2026-03".parse().unwrap())
    });
    assert_eq!(outcome.diagnostics.len(), 1);
    assert_eq!(
        outcome.diagnostics[0].message,
        format!(
            "Доставка {} не проведена",
            draft["number"].as_str().unwrap()
        )
    );
    // The revaluation of monetary items is a core step (service «Валюта»); the core's general
    // closing steps are left out here.
    let all = t.ok("meta.closingSteps", json!({}));
    let steps: Vec<Value> = all
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| !engine::closing::steps::GENERAL.contains(&s["code"].as_str().unwrap()))
        .cloned()
        .collect();
    assert_eq!(
        json!(steps),
        json!([{"code": "fx_revaluation", "label": "Переоцінка валютних залишків", "order": 10, "scope": "EVERY_MONTH",
                "module": "engine", "postsTo": ["714", "945", "744", "974", "30", "31", "33", "36", "37", "50", "55", "60", "63", "68"]},
               {"code": "shop_delivery_check", "label": "Перевірка доставок", "order": 44, "scope": "EVERY_MONTH",
                "module": "shop", "postsTo": []}])
    );
    // catalog validation
    let err = t.err(
        "catalog.save",
        json!({"type": "shop_courier", "item": {"name": "X", "data": {"phone": "123"}}}),
    );
    assert_eq!(err.message, "Телефон має бути у форматі +380…");
}
