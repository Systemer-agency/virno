//! Test harness: the VAT module plus test-only documents that stand in for the trade and cash
//! modules. They write `vat_events` and GL entries the way the spec prescribes:
//!
//! * `test_sale` — goods at prices including VAT: Dt 361 Ct 702 (gross) and VAT by the first-event
//!   scheme (`engine::vat::liability`): the part of the VAT covered by the advance open before the
//!   sale Dt 702 Ct 643, the rest Dt 702 Ct 641 (ПДВ); `vat_events` out/shipment per row. The open
//!   advance is the cover of the contract in `vat_events` (payments − shipments + returns) just
//!   before the document — the doubles post no `settlements`;
//! * `test_return` — Dt 704 Ct 361 (gross), Dt 643 Ct 704 (VAT), `vat_events` out/return;
//! * `test_receipt` — customer payment Dt 311 Ct 681 (or a refund Dt 681 Ct 311 with
//!   `refund = true`), `vat_events` out/payment (expense for a refund); the part of a payment that
//!   becomes an advance books its VAT Dt 643 Ct 641 (ПДВ), a refund books none;
//! * `test_purchase` — Dt 92 Ct 631 (net), Dt 644 Ct 631 (VAT), `vat_events` in/shipment;
//! * `test_supplier_payment` — Dt 371 Ct 311, `vat_events` in/payment;
//! * `test_supplier_return` — Dt 631 Ct 92 (net), Dt 631 Ct 644 (VAT), `vat_events` in/return,
//!   `header.receipt` refers to the purchase;
//! * catalog `bank_account` with `kind` = `current` / `vat` (СЕА ПДВ);
//! * register `trade.customs_vat` and `test_customs` — a customs declaration (VAT base and VAT by
//!   rate, and Dt 641 (ПДВ) Ct 377, as `mod-trade` writes them), read through a test provider of
//!   the port `engine::ports::ImportVat` ([`TestCustoms`]);
//! * `test_special` — an event `min_base` (п. 188.1) or `conditional` (п. 198.5) with its entry Dt
//!   949 / 947 Ct 641 (ПДВ), as `mod-trade` / `mod-inventory` write them;
//! * `test_export_sale` — an export sale in a foreign currency: rows in the currency, the hryvnia
//!   value at the rate of the advance (`header.amountUah`), Dt 362 Ct 702, an event out/shipment at
//!   `0_export`; `header.customsDeclarationDate` / `…Number`;
//! * `retail.sales_report` — a Z-report of the retail module: sales of the day (`goods`) and
//!   returns (`returns` with `saleDate`), events shipment + payment for the sales and return +
//!   payment (−) with `attrs.saleDate` for the returns of earlier days; its daily tax invoice
//!   grouped by `test.taxInvoiceGrouping`, the way the retail module groups by
//!   `retail.taxInvoiceGrouping`;
//! * `trade.purchase_receipt` — a purchase of services (act) for the tax invoice of type 14: rows
//!   in the contract currency, Dt 92 Ct 632 at the rate of the document date.
#![allow(
    dead_code,
    reason = "shared by the files of this test binary; each uses a part of it"
)]

use engine::prelude::*;
use engine::testing::{FnDocument, TestApp, TestFields, amount, date};
use mod_vat::VatModule;

/// The `test` section of the retail module double: the grouping of type 11 daily tax invoices
/// (`retail.taxInvoiceGrouping` of the real module), not shown on the policy form.
#[derive(engine::typed::DocFields, engine::policy::PolicySection, Debug, Clone, PartialEq)]
#[policy(section = "test")]
struct TestRetailPolicy {
    #[field(label = "Зведені податкові накладні роздрібної торгівлі (тип 11)")]
    #[option(
        internal,
        reason = "опція тестового двійника модуля роздрібної торгівлі"
    )]
    tax_invoice_grouping: Option<TestGrouping>,
}

/// Grouping values of the double.
#[derive(engine::typed::FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
enum TestGrouping {
    #[value(code = "DAY_ORG", label = "Одна на день по підприємству")]
    DayOrg,
    #[value(code = "DAY_STORE", label = "Одна на день по магазину")]
    DayStore,
    #[value(code = "Z_REPORT", label = "Одна на Z-звіт")]
    ZReport,
}

/// The VAT rates of the fixtures (the core's built-in list on a test date).
fn vr() -> engine::vat::VatRates {
    engine::testing::vat_rates_on(kernel::date!(2026, 1, 1))
}

/// The basis points of a rate code by the built-in list of the rates.
fn rate_bp(code: &str) -> i64 {
    vr().bp_of(code)
}

fn goods_table() -> TableMeta {
    TableMeta::new(
        "goods",
        "Товари",
        vec![
            FieldMeta::reference("item", "Номенклатура", "item").required(),
            FieldMeta::qty("qty", "Кількість").required(),
            FieldMeta::price("price", "Ціна з ПДВ").required(),
            FieldMeta::string("vatRate", "Ставка"),
            FieldMeta::amount("amount", "Сума з ПДВ"),
            FieldMeta::amount("vat", "ПДВ"),
        ],
    )
}

/// Recalc of test goods: amount (gross) = price × qty, VAT = gross × r / (1 + r); totals
/// `total` and `vat`.
fn recalc_goods(_ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
    let mut total = Amount::ZERO;
    let mut total_vat = Amount::ZERO;
    for row in doc.rows_mut("goods") {
        let gross = row.get_price("price")? * row.get_qty("qty")?;
        let rate = match row.get_str("vatRate").unwrap() {
            s if s.is_empty() => "20".to_string(),
            s => s,
        };
        let vat = mod_vat::model::rates::vat_in_gross(&vr(), gross, &rate);
        row.put("vatRate", rate);
        row.put("amount", gross);
        row.put("vat", vat);
        total += gross;
        total_vat += vat;
    }
    doc.totals.put("total", total);
    doc.totals.put("vat", total_vat);
    Ok(())
}

/// The supply lines of the test Z-report, as the retail module gives them
/// (`RetailSalesReport::supply_lines`, `engine::vat::daily_invoice`): for every rate, the goods at
/// the receipt price less the same-day returns, with the VAT the posting booked (the VAT of the
/// sales rows less that of the same-day returns); a return of an earlier day is a quantity-change
/// line dated with the day of the sale.
fn z_supply_lines(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
) -> Result<Vec<engine::vat::supply::SupplyLine>> {
    use engine::typed::TypedRow as _;
    use engine::vat::daily_invoice::{DayCheck, day_invoice_lines};
    use engine::vat::supply::{LineChange, SupplyLine};
    let rates = engine::vat::VatRates::on(ctx, doc.date)?;
    let line = |item: Id,
                qty: kernel::Qty,
                net_price: Option<kernel::Price>,
                gross: Amount,
                vat: Amount,
                rate: &str,
                change: LineChange,
                date: Option<kernel::Date>|
     -> Result<SupplyLine> {
        let card = ctx
            .catalog_item_opt(&item)?
            .ok_or_else(|| Error::business("Немає номенклатури рядка Z-звіту"))?;
        let f = engine::core_catalogs::ItemData::F;
        Ok(SupplyLine {
            table: String::new(),
            row: 0,
            item: Some(item),
            description: card.name.clone(),
            code: engine::vat::supply::item_code(&card)?,
            service: card.data.read(f.kind)? == Some(engine::core_catalogs::ItemKind::Service),
            unit: card.data.read(f.unit)?.map(|u| u.id()),
            qty,
            net_price,
            weight: kernel::Exact::from(gross),
            rate: rate.to_string(),
            unit_codes: kernel::values::unit_codes::UnitCodes::EMPTY,
            returned_codes: kernel::values::unit_codes::UnitCodes::EMPTY,
            unit_codes_confirmed: false,
            change,
            free: false,
            date,
            vat: Some(vat),
        })
    };
    let rate_of = |code: String| {
        if code.is_empty() {
            "20".to_string()
        } else {
            code
        }
    };
    // The day's receipts by rate: (rate, receipts, posted VAT).
    let mut by_rate: Vec<(String, Vec<DayCheck<Id>>, Amount)> = Vec::new();
    let mut add = |rate: String, check: DayCheck<Id>, vat: Amount| match by_rate
        .iter_mut()
        .find(|(r, ..)| *r == rate)
    {
        Some(e) => {
            e.1.push(check);
            e.2 += vat;
        }
        None => by_rate.push((rate, vec![check], vat)),
    };
    for row in doc.rows("goods") {
        let Some(item) = row.get_id("item")? else {
            continue;
        };
        let qty = row.get_qty("qty")?;
        add(
            rate_of(row.get_str("vatRate").unwrap()),
            DayCheck {
                key: item,
                price: row.get_price("price")?,
                qty,
                gross: row.get_amount("amount")?,
            },
            row.get_amount("vat")?,
        );
    }
    let mut out = Vec::new();
    for row in doc.rows("returns") {
        let Some(item) = row.get_id("item")? else {
            continue;
        };
        let (qty, price) = (row.get_qty("qty")?, row.get_price("price")?);
        let rate = rate_of(row.get_str("vatRate").unwrap());
        let gross = price * qty;
        let vat = mod_vat::model::rates::vat_in_gross(&vr(), gross, &rate);
        match row.get_date("saleDate")?.filter(|d| *d != doc.date) {
            Some(sale) => out.push(line(
                item,
                qty,
                None,
                gross,
                vat,
                &rate,
                LineChange::Quantity,
                Some(sale),
            )?),
            None => add(
                rate,
                DayCheck {
                    key: item,
                    price,
                    qty: -qty,
                    gross: -gross,
                },
                -vat,
            ),
        }
    }
    let mut day = Vec::new();
    for (code, checks, vat) in by_rate {
        let rate = engine::vat::VatRate::parse(&code)
            .ok_or_else(|| Error::business(format!("Невідома ставка {code}")))?;
        for d in day_invoice_lines(&rates, rate, &checks, vat) {
            day.push(line(
                d.key,
                d.qty,
                Some(d.net_price),
                d.gross,
                d.vat,
                &code,
                LineChange::Supply,
                None,
            )?);
        }
    }
    day.extend(out);
    Ok(day)
}

fn header_ids(doc: &Document) -> Result<(Id, Option<Id>)> {
    Ok((
        doc.header.req_id("counterparty", "Контрагент")?,
        doc.header.get_id("contract")?,
    ))
}

fn subs(cp: Id, contract: Option<Id>) -> [String; 2] {
    [
        cp.to_string(),
        contract.map(|c| c.to_string()).unwrap_or_default(),
    ]
}

/// The subconto of one side of 643, with its «Вид залишку ПДВ» kind.
fn subs643(
    ctx: &dyn PostingReads,
    cp: Id,
    contract: Option<Id>,
    kind: engine::vat::Kind643,
) -> Result<[String; 3]> {
    let [a, b] = subs(cp, contract);
    Ok([a, b, engine::vat::balance_kind::kind_id(ctx, kind)?])
}

/// The first-event cover of the contract before the document (`engine::vat::cover`): its
/// advance is the one whose VAT is on 643 (a return of paid goods leaves the seller's debt, not
/// an advance).
fn open_cover(
    ctx: &PostingCtx<'_>,
    org: &Id,
    cp: Id,
    contract: Option<Id>,
    before: MomentBound,
) -> Result<engine::vat::cover::Cover> {
    // The documents of the test name no invoice for payment: the contract key.
    engine::vat::cover::walk(
        ctx,
        org,
        "OUT",
        (&cp, contract.as_ref(), None),
        before,
        |_, _, _, _| {},
    )
}

fn event(direction: &str, kind: &str, cp: Id, contract: Option<Id>, receipt: bool) -> RegMovement {
    let m = if receipt {
        RegMovement::receipt("vat_events")
    } else {
        RegMovement::expense("vat_events")
    };
    m.dim("counterparty", cp)
        .dim_opt("contract", contract)
        .dim("direction", direction)
        .dim("event", kind)
}

fn header_fields(meta: DocumentTypeMeta) -> DocumentTypeMeta {
    meta.field(
        FieldMeta::reference("counterparty", "Контрагент", "counterparty")
            .party(engine::meta::PartyMeta::default().settles())
            .required(),
    )
    .field(FieldMeta::reference("contract", "Договір", "contract"))
}

fn register_test_types(m: &mut ModuleBuilder<'_>) {
    register_behaviour_doubles(m);
    m.document(
        FnDocument::new(
            header_fields(DocumentTypeMeta::new(
                "test_sale",
                "Реалізація (тест)",
                "Реалізації",
                "test",
            ))
            // A sale to a customer, as `mod-trade` declares it: the generator takes advance invoice
            // rows from a payment's base document only if it is such a document.
            .capability(Cap::Supply(engine::settlements::Side::Customer))
            .table(goods_table()),
            |ctx, doc| {
                let (cp, contract) = header_ids(doc)?;
                let mut set = MovementSet::new();
                // The VAT covered by the open advance closes 643, the rest goes to 641.
                let advance = open_cover(
                    ctx,
                    &doc.org,
                    cp,
                    contract,
                    MomentBound::Before(doc.moment()),
                )?
                .advance();
                let mut total = Amount::ZERO;
                let mut lines = Vec::new();
                for row in doc.rows("goods") {
                    total += row.get_amount("amount")?;
                    lines.push((
                        row.get_str("vatRate").unwrap(),
                        row.get_amount("amount")?,
                        row.get_amount("vat")?,
                    ));
                }
                let lines: Vec<(&str, Amount, Amount)> =
                    lines.iter().map(|(r, g, v)| (r.as_str(), *g, *v)).collect();
                let covered = engine::vat::liability::covered_by_advance_lines(
                    &vr(),
                    &lines,
                    kernel::CurAmount::uah(advance.min_of(total)),
                    kernel::CurAmount::uah(total),
                )?;
                let tax = engine::vat::liability::vat_tax_id(ctx)?;
                for (i, row) in doc.rows("goods").iter().enumerate() {
                    let item = row.req_id("item", "Номенклатура")?;
                    let gross = row.get_amount("amount")?;
                    let vat = row.get_amount("vat")?;
                    set.entry(
                        GlEntry::new("361", "702", gross)
                            .dr_subs(subs(cp, contract))
                            .cr_subs([item]),
                    );
                    for e in engine::vat::liability::supply(
                        GlEntry::new("702", "643", vat)
                            .dr_subs([item])
                            .cr_subs(subs643(ctx, cp, contract, engine::vat::Kind643::Advance)?),
                        covered[i],
                        tax.as_deref(),
                    ) {
                        if !e.amount.is_zero() {
                            set.entry(e);
                        }
                    }
                    set.movement(
                        event("OUT", "SHIPMENT", cp, contract, true)
                            .amount("amountWithVat", gross)
                            .amount("vatAmount", vat)
                            .int("rateBp", rate_bp(&row.get_str("vatRate").unwrap()))
                            .attrs(json!({"vatRate": row.get_str("vatRate").unwrap()})),
                    );
                }
                Ok(set)
            },
        )
        .with_recalc(recalc_goods),
    );
    m.document(
        FnDocument::new(
            header_fields(DocumentTypeMeta::new(
                "test_return",
                "Повернення від покупця (тест)",
                "Повернення",
                "test",
            ))
            .table(goods_table()),
            |ctx, doc| {
                let (cp, contract) = header_ids(doc)?;
                let mut set = MovementSet::new();
                for row in doc.rows("goods") {
                    let item = row.req_id("item", "Номенклатура")?;
                    let gross = row.get_amount("amount")?;
                    let vat = row.get_amount("vat")?;
                    set.entry(
                        GlEntry::new("704", "361", gross)
                            .dr_subs([item])
                            .cr_subs(subs(cp, contract)),
                    );
                    set.entry(
                        GlEntry::new("643", "704", vat)
                            .dr_subs(subs643(
                                ctx,
                                cp,
                                contract,
                                engine::vat::Kind643::PendingAdjustment,
                            )?)
                            .cr_subs([item]),
                    );
                    set.movement(
                        event("OUT", "RETURN", cp, contract, true)
                            .amount("amountWithVat", gross)
                            .amount("vatAmount", vat)
                            .int("rateBp", rate_bp(&row.get_str("vatRate").unwrap()))
                            .attrs(json!({"vatRate": row.get_str("vatRate").unwrap()})),
                    );
                }
                Ok(set)
            },
        )
        .with_recalc(recalc_goods),
    );
    m.document(
        FnDocument::new(
            header_fields(DocumentTypeMeta::new(
                "test_receipt",
                "Оплата покупця (тест)",
                "Оплати",
                "test",
            ))
            .field(FieldMeta::amount("amount", "Сума").required())
            .field(FieldMeta::boolean("refund", "Повернення коштів"))
            .table(goods_table()),
            |ctx, doc| {
                let (cp, contract) = header_ids(doc)?;
                let gross = doc.header.get_amount("amount")?;
                let vat = mod_vat::model::rates::vat_in_gross(&vr(), gross, "20");
                let refund = doc.header.get_bool("refund").unwrap();
                let mut set = MovementSet::new();
                let entry = if refund {
                    GlEntry::new("681", "311", gross).dr_subs(subs(cp, contract))
                } else {
                    GlEntry::new("311", "681", gross).cr_subs(subs(cp, contract))
                };
                set.entry(entry);
                // The part of the payment over the net shipments is an advance, its VAT is the
                // liability of the payment (Дт 643 Кт 641); a refund books none.
                if !refund {
                    let mut cover = open_cover(
                        ctx,
                        &doc.org,
                        cp,
                        contract,
                        MomentBound::Before(doc.moment()),
                    )?;
                    let before = cover.advance();
                    cover.pay(gross);
                    let after = cover.advance();
                    let tax = engine::vat::liability::vat_tax_id(ctx)?;
                    if let Some(e) = engine::vat::liability::advance(
                        subs643(ctx, cp, contract, engine::vat::Kind643::Advance)?,
                        engine::vat::liability::advance_part_vat(
                            &vr(),
                            vat,
                            after - before,
                            gross,
                            "20",
                        ),
                        tax.as_deref(),
                        "Податкові зобов'язання з ПДВ з одержаного авансу".into(),
                    ) {
                        set.entry(e);
                    }
                } else if let Some(contract_id) = contract {
                    // The VAT of the refunded advance waits for the adjustment as «зменшення», as
                    // `mod-cash` books it (`liability::refund_decrease`).
                    use engine::vat::{Kind643, balance_kind};
                    let before = MomentBound::Before(doc.moment());
                    let held = balance_kind::kind_balance(
                        ctx,
                        &doc.org,
                        &cp.to_string(),
                        &contract_id.to_string(),
                        Kind643::Advance,
                        before,
                    )?;
                    let (decrease, whole) = engine::vat::liability::refund_decrease(
                        ctx,
                        &doc.org,
                        (&cp, &contract_id, engine::settlements::DealKey::Contract),
                        before,
                        gross,
                    )?;
                    let part = if whole {
                        held
                    } else {
                        mod_vat::model::rates::vat_in_gross(&vr(), decrease, "20")
                    };
                    if let Some(e) = balance_kind::transition(
                        ctx,
                        [Some(cp.to_string()), Some(contract_id.to_string())],
                        Kind643::Advance,
                        Kind643::PendingAdjustment,
                        part.min_of(held.max_of(Amount::ZERO)),
                        "ПДВ повернутого авансу",
                    )? {
                        set.entry(e);
                    }
                }
                set.movement(
                    event("OUT", "PAYMENT", cp, contract, !refund)
                        .amount("amountWithVat", gross)
                        .amount("vatAmount", vat)
                        .int("rateBp", 2000),
                );
                Ok(set)
            },
        )
        .with_recalc(|_ctx, doc| {
            let a = doc.header.get_amount("amount")?;
            doc.totals.put("total", a);
            Ok(())
        }),
    );
    m.document(
        FnDocument::new(
            header_fields(DocumentTypeMeta::new(
                "test_purchase",
                "Надходження (тест)",
                "Надходження",
                "test",
            ))
            .table(goods_table()),
            |ctx, doc| {
                let (cp, contract) = header_ids(doc)?;
                let expense = ctx.require_catalog_by_code("expense_item", "other")?.id;
                let mut set = MovementSet::new();
                for row in doc.rows("goods") {
                    let gross = row.get_amount("amount")?;
                    let vat = row.get_amount("vat")?;
                    set.entry(
                        GlEntry::new("92", "631", gross - vat)
                            .dr_subs([expense])
                            .cr_subs(subs(cp, contract)),
                    );
                    set.entry(
                        GlEntry::new("644", "631", vat)
                            .dr_subs(subs(cp, contract))
                            .cr_subs(subs(cp, contract)),
                    );
                    set.movement(
                        event("IN", "SHIPMENT", cp, contract, true)
                            .amount("amountWithVat", gross)
                            .amount("vatAmount", vat)
                            .int("rateBp", rate_bp(&row.get_str("vatRate").unwrap()))
                            .attrs(json!({"vatRate": row.get_str("vatRate").unwrap()})),
                    );
                }
                Ok(set)
            },
        )
        .with_recalc(recalc_goods),
    );
    m.document(
        FnDocument::new(
            header_fields(DocumentTypeMeta::new(
                "test_supplier_return",
                "Повернення постачальнику (тест)",
                "Повернення постачальникам",
                "test",
            ))
            .field(
                FieldMeta::document_ref("receipt", "Надходження", "test_purchase")
                    .link(engine::links::LinkKind::TaxDocument),
            )
            .table(goods_table()),
            |ctx, doc| {
                let (cp, contract) = header_ids(doc)?;
                let expense = ctx.require_catalog_by_code("expense_item", "other")?.id;
                let mut set = MovementSet::new();
                for row in doc.rows("goods") {
                    let gross = row.get_amount("amount")?;
                    let vat = row.get_amount("vat")?;
                    set.entry(
                        GlEntry::new("631", "92", gross - vat)
                            .dr_subs(subs(cp, contract))
                            .cr_subs([expense]),
                    );
                    set.entry(
                        GlEntry::new("631", "644", vat)
                            .dr_subs(subs(cp, contract))
                            .cr_subs(subs(cp, contract)),
                    );
                    set.movement(
                        event("IN", "RETURN", cp, contract, true)
                            .amount("amountWithVat", gross)
                            .amount("vatAmount", vat)
                            .int("rateBp", rate_bp(&row.get_str("vatRate").unwrap()))
                            .attrs(json!({"vatRate": row.get_str("vatRate").unwrap()})),
                    );
                }
                Ok(set)
            },
        )
        .with_recalc(recalc_goods),
    );
    m.document(
        FnDocument::new(
            header_fields(DocumentTypeMeta::new(
                "test_supplier_payment",
                "Оплата постачальнику (тест)",
                "Оплати постачальникам",
                "test",
            ))
            .field(FieldMeta::amount("amount", "Сума").required()),
            |_ctx, doc| {
                let (cp, contract) = header_ids(doc)?;
                let gross = doc.header.get_amount("amount")?;
                let mut set = MovementSet::new();
                set.entry(GlEntry::new("371", "311", gross).dr_subs(subs(cp, contract)));
                set.movement(
                    event("IN", "PAYMENT", cp, contract, true)
                        .amount("amountWithVat", gross)
                        .amount(
                            "vatAmount",
                            mod_vat::model::rates::vat_in_gross(&vr(), gross, "20"),
                        )
                        .int("rateBp", 2000),
                );
                Ok(set)
            },
        )
        .with_recalc(|_ctx, doc| {
            let a = doc.header.get_amount("amount")?;
            doc.totals.put("total", a);
            Ok(())
        }),
    );
}

/// The provider of `engine::ports::ImportVat` over the test register `trade.customs_vat`.
pub struct TestCustoms;

impl engine::ports::ImportVat for TestCustoms {
    fn movements(
        &self,
        ctx: &dyn PostingReads,
        org: &Id,
        from: Option<Date>,
        to: Date,
    ) -> Result<Vec<engine::ports::ImportVatMove>> {
        let mut q =
            MovementQuery::new("trade.customs_vat", *org).through(MomentBound::end_of_day(to));
        if let Some(from) = from {
            q = q.after(MomentBound::start_of_day(from));
        }
        Ok(ctx
            .movements(&q)?
            .into_iter()
            .map(|m| {
                let sign = if m.sign < 0 {
                    -Decimal::ONE
                } else {
                    Decimal::ONE
                };
                engine::ports::ImportVatMove {
                    recorder: m.recorder_id,
                    date: m.moment.date,
                    rate: m.row.dim("rate").unwrap_or_default().to_string(),
                    base: m.row.amount("base").unwrap().mul_dec(sign),
                    vat: m.row.amount("vat").unwrap().mul_dec(sign),
                }
            })
            .collect())
    }

    fn first_date(&self, ctx: &dyn engine::BoundedReads, org: &Id) -> Result<Option<Date>> {
        ctx.first_movement_date("trade.customs_vat", org)
    }
}

fn register_behaviour_doubles(m: &mut ModuleBuilder<'_>) {
    m.contribute::<dyn engine::ports::ImportVat>(TestCustoms);
    m.register(
        RegisterDef::turnover("trade.customs_vat", "ПДВ за митними деклараціями (тест)")
            .dim("rate", "Ставка", None)
            .resource("base", "База", ResourceKind::Amount)
            .resource("vat", "ПДВ", ResourceKind::Amount),
    );
    m.document(FnDocument::new(
        DocumentTypeMeta::new("test_customs", "Митна декларація (тест)", "МД", "test")
            .capability(Cap::CustomsImport)
            .field(FieldMeta::string("rate", "Ставка"))
            .field(FieldMeta::amount("base", "База"))
            .field(FieldMeta::amount("vat", "ПДВ")),
        |ctx, doc| {
            let mut set = MovementSet::new();
            let vat = doc.header.get_amount("vat")?;
            set.movement(
                RegMovement::receipt("trade.customs_vat")
                    .dim("rate", doc.header.get_str("rate").unwrap())
                    .amount("base", doc.header.get_amount("base")?)
                    .amount("vat", vat),
            );
            // The import VAT as a tax credit, as `mod-trade` posts it (Дт 641 (ПДВ) Кт 377): the
            // return (line 11) and the ledger agree (`vat.declaration_matches_ledger`).
            let tax = ctx.require_catalog_by_code("tax", "vat")?;
            set.entry(GlEntry::new("641", "377", vat).dr_subs([tax.id]));
            Ok(set)
        },
    ));
    m.document(FnDocument::new(
        DocumentTypeMeta::new("test_special", "Подія ПДВ (тест)", "Події", "test")
            .field(
                FieldMeta::reference("counterparty", "Контрагент", "counterparty")
                    .party(engine::meta::PartyMeta::default().settles()),
            )
            .field(FieldMeta::reference("contract", "Договір", "contract"))
            .field(FieldMeta::string("event", "Подія"))
            .field(FieldMeta::amount("base", "База"))
            .field(FieldMeta::string("rate", "Ставка"))
            .table(goods_table()),
        |ctx, doc| {
            let cp = doc.header.get_id("counterparty")?;
            let contract = doc.header.get_id("contract")?;
            let event = doc.header.get_str("event").unwrap();
            let tax = engine::vat::liability::vat_tax_id(ctx)?;
            let rate = match doc.header.get_str("rate").unwrap() {
                r if r.is_empty() => "20".to_string(),
                r => r,
            };
            let base = doc.header.get_amount("base")?;
            let vat = mod_vat::model::rates::vat_on(&vr(), base, &rate);
            let account = if event == "MIN_BASE" { "949" } else { "947" };
            let mut set = MovementSet::new();
            // This VAT is never offset against an advance: it goes straight to 641 (ПДВ).
            set.entry(engine::vat::liability::direct(
                GlEntry::new(account, "643", vat)
                    .cr_subs([cp, contract].map(|v| v.map(|i| i.to_string()).unwrap_or_default())),
                tax.as_deref(),
            ));
            set.movement(
                RegMovement::receipt("vat_events")
                    .dim_opt("counterparty", cp)
                    .dim_opt("contract", contract)
                    .dim("direction", "OUT")
                    .dim("event", event)
                    .amount("amountWithVat", base + vat)
                    .amount("vatAmount", vat)
                    .int("rateBp", rate_bp(&rate))
                    .attrs(json!({"vatRate": rate})),
            );
            Ok(set)
        },
    ));
    m.document(
        FnDocument::new(
            header_fields(DocumentTypeMeta::new(
                "test_export_sale",
                "Експортна реалізація (тест)",
                "Експорт",
                "test",
            ))
            .field(FieldMeta::amount("amountUah", "Сума, грн"))
            .field(FieldMeta::string("customsDeclarationNumber", "МД №"))
            .field(FieldMeta::date("customsDeclarationDate", "Дата МД"))
            .table(goods_table()),
            |_ctx, doc| {
                let (cp, contract) = header_ids(doc)?;
                let uah = doc.header.get_amount("amountUah")?;
                let mut set = MovementSet::new();
                set.entry(GlEntry::new("362", "702", uah).dr_subs(subs(cp, contract)));
                set.movement(
                    event("OUT", "SHIPMENT", cp, contract, true)
                        .amount("amountWithVat", uah)
                        .amount("vatAmount", Amount::ZERO)
                        .int("rateBp", 0)
                        .attrs(json!({"vatRate": "0_export"})),
                );
                Ok(set)
            },
        )
        .with_recalc(|ctx, doc| {
            for row in doc.rows_mut("goods") {
                row.put("vatRate", "0_export");
            }
            recalc_goods(ctx, doc)
        }),
    );
    m.document(
        FnDocument::new(
            header_fields(DocumentTypeMeta::new(
                "retail.sales_report",
                "Звіт про роздрібні продажі (тест)",
                "Z-звіти",
                "test",
            ))
            .capability(Cap::RetailDailyReport)
            .field(FieldMeta::string("store", "Магазин"))
            .table(goods_table())
            .table(TableMeta::new(
                "returns",
                "Повернення",
                vec![
                    FieldMeta::reference("item", "Номенклатура", "item").required(),
                    FieldMeta::qty("qty", "Кількість").required(),
                    FieldMeta::price("price", "Ціна з ПДВ").required(),
                    FieldMeta::string("vatRate", "Ставка"),
                    FieldMeta::amount("amount", "Сума з ПДВ"),
                    FieldMeta::amount("vat", "ПДВ"),
                    FieldMeta::date("saleDate", "Дата продажу"),
                ],
            )),
            |ctx, doc| {
                let (cp, contract) = header_ids(doc)?;
                let mut set = MovementSet::new();
                for row in doc.rows("goods") {
                    let gross = row.get_amount("amount")?;
                    let vat = row.get_amount("vat")?;
                    let rate = row.get_str("vatRate").unwrap();
                    set.entry(GlEntry::new("301", "702", gross));
                    if !vat.is_zero() {
                        // A retail sale is never offset against an advance: Кт 641.
                        set.entry(engine::vat::liability::direct(
                            GlEntry::new("702", "643", vat).cr_subs(subs(cp, contract)),
                            engine::vat::liability::vat_tax_id(ctx)?.as_deref(),
                        ));
                    }
                    for kind in ["SHIPMENT", "PAYMENT"] {
                        set.movement(
                            event("OUT", kind, cp, contract, true)
                                .amount("amountWithVat", gross)
                                .amount("vatAmount", vat)
                                .int("rateBp", rate_bp(&rate))
                                .attrs(json!({"vatRate": rate})),
                        );
                    }
                }
                for row in doc.rows("returns") {
                    let qty = row.get_qty("qty")?;
                    let gross = row.get_price("price")? * qty;
                    let rate = match row.get_str("vatRate").unwrap() {
                        r if r.is_empty() => "20".to_string(),
                        r => r,
                    };
                    let vat = mod_vat::model::rates::vat_in_gross(&vr(), gross, &rate);
                    let sale_date = row.get_date("saleDate")?.unwrap_or(doc.date);
                    set.entry(GlEntry::new("704", "301", gross));
                    set.entry(GlEntry::new("643", "704", vat).dr_subs(subs643(
                        ctx,
                        cp,
                        contract,
                        engine::vat::Kind643::PendingAdjustment,
                    )?));
                    set.movement(
                        event("OUT", "RETURN", cp, contract, true)
                            .amount("amountWithVat", gross)
                            .amount("vatAmount", vat)
                            .int("rateBp", rate_bp(&rate))
                            .attrs(json!({"vatRate": rate, "saleDate": sale_date})),
                    );
                    set.movement(
                        event("OUT", "PAYMENT", cp, contract, false)
                            .amount("amountWithVat", gross)
                            .amount("vatAmount", vat)
                            .int("rateBp", rate_bp(&rate))
                            .attrs(json!({"vatRate": rate, "saleDate": sale_date})),
                    );
                }
                Ok(set)
            },
        )
        .with_recalc(recalc_goods),
    );
    // The grouping of a Z-report's daily tax invoice, which the retail module takes from its option
    // `retail.taxInvoiceGrouping` (`engine::vat::daily_invoice`); the double keeps the option in
    // the section of the test registration module, `test` (D03).
    let group: engine::vat::DailyGroup = |policy, z| {
        let grouping = policy.section::<TestRetailPolicy>()?.tax_invoice_grouping;
        Ok(match grouping {
            Some(TestGrouping::DayStore) => z.header.get_str("store").unwrap(),
            Some(TestGrouping::ZReport) => z.id.to_string(),
            Some(TestGrouping::DayOrg) | None => String::new(),
        })
    };
    // And declares the key, as the retail module does (PK1: an undeclared key is refused).
    m.policy(engine::app::Policy::typed::<TestRetailPolicy>(|_, f| {
        f.into()
    }));
    engine::document_kind!(RetailSalesReport = "retail.sales_report");
    m.contribute::<engine::vat::DailyInvoiceGroups>(
        engine::app::ByDocType::of::<RetailSalesReport>(group),
    );
    // Also gives the supply lines, as the retail module does (the type 11 tax invoice takes its
    // rows from them).
    let lines: engine::vat::supply::SupplyLinesFn = z_supply_lines;
    m.contribute::<engine::vat::supply::SupplyLinesOf>(engine::app::ByDocType::of::<
        RetailSalesReport,
    >(lines));
    m.document(
        FnDocument::new(
            header_fields(DocumentTypeMeta::new(
                "trade.purchase_receipt",
                "Надходження товарів і послуг (тест)",
                "Надходження",
                "test",
            ))
            .capability(Cap::Supply(engine::settlements::Side::Supplier))
            .capability(Cap::VatFirstEvent(engine::settlements::Side::Supplier))
            .capability(Cap::GoodsReceipt)
            .table(TableMeta::new(
                "services",
                "Послуги",
                vec![
                    FieldMeta::reference("item", "Номенклатура", "item").required(),
                    FieldMeta::qty("qty", "Кількість"),
                    FieldMeta::price("price", "Ціна").required(),
                    FieldMeta::amount("amount", "Сума"),
                ],
            )),
            |ctx, doc| {
                let (cp, contract) = header_ids(doc)?;
                let currency = mod_vat::invoices::documents::contract_currency(ctx, contract)?;
                let code = kernel::Currency::parse(&currency).expect("a currency of ISO 4217");
                let rate = kernel::FxRate::entered(code, ctx.rate(&currency)?).expect("a rate");
                let mut set = MovementSet::new();
                for row in doc.rows("services") {
                    let uah = rate.convert(kernel::CurAmount::new(
                        row.get_price("price")? * row.get_qty("qty")?,
                        code,
                    ))?;
                    set.entry(GlEntry::new("92", "632", uah).cr_subs(subs(cp, contract)));
                }
                Ok(set)
            },
        )
        .with_recalc(|_ctx, doc| {
            let mut total = Amount::ZERO;
            for row in doc.rows_mut("services") {
                let a = row.get_price("price")? * row.get_qty("qty")?;
                row.put("amount", a);
                total += a;
            }
            doc.totals.put("total", total);
            doc.totals.put("vat", Amount::ZERO);
            Ok(())
        }),
    );
}

/// A test application with the regulated reports module (journal of submissions).
pub fn regforms_app_on(today: &str) -> TestApp {
    TestApp::builder()
        .platform(regforms::RegformsModule)
        .module(VatModule)
        .configure(register_test_types)
        .today(date(today))
        .build()
}

/// A test world: an organization (VAT payer), a buyer with a sale contract, a supplier with a
/// purchase contract, goods with УКТЗЕД and a service with ДКПП.
pub struct World {
    pub t: TestApp,
    pub org: Id,
    pub buyer: Id,
    pub sale: Id,
    pub supplier: Id,
    pub purchase: Id,
    pub sugar: Id,
    pub coffee: Id,
    pub service: Id,
}

pub fn app_on(today: &str) -> TestApp {
    TestApp::builder()
        .module(VatModule)
        .configure(register_test_types)
        .today(date(today))
        .build()
}

/// [`app_on`] with more types of the test (`extra`: a stub document judged by the rules).
pub fn app_with(today: &str, extra: impl Fn(&mut ModuleBuilder<'_>)) -> TestApp {
    TestApp::builder()
        .module(VatModule)
        .configure(move |m| {
            register_test_types(m);
            extra(m);
        })
        .today(date(today))
        .build()
}

/// [`app_on`] with the print module (generic forms and `print.*`) for print form tests.
pub fn print_app_on(today: &str) -> TestApp {
    // Includes `regforms`: the printed tax invoice form is compared with its ЄРПН file.
    TestApp::builder()
        .platform(print::PrintModule)
        .platform(regforms::RegformsModule)
        .module(VatModule)
        .configure(register_test_types)
        .today(date(today))
        .build()
}

impl World {
    pub fn new() -> World {
        Self::on("2026-03-15")
    }

    pub fn on(today: &str) -> World {
        Self::with_app(app_on(today))
    }

    /// The world in an application with the regulated reports module.
    pub fn with_regforms(today: &str) -> World {
        Self::with_app(regforms_app_on(today))
    }

    pub fn with_app(mut t: TestApp) -> World {
        let org = t.org("ТОВ «Приклад»");
        let buyer = vat_payer(&mut t, "ТОВ «Покупець»", "40000101", "400001010001");
        let sale = t.contract(org, engine::typed::Ref::new(buyer), "SALE");
        let supplier = vat_payer(&mut t, "ТОВ «Постачальник»", "40000202", "400002020002");
        let purchase = t.contract(org, engine::typed::Ref::new(supplier), "PURCHASE");
        let sugar = t.goods("Цукор");
        let unit = t.unit("pcs");
        let coffee = t.catalog(
            "item",
            "Кава",
            json!({"kind": "GOODS", "unit": unit, "vatRate": "20", "uktzed": "0901"}),
        );
        let service = t.service("Консультація");
        World {
            t,
            org,
            buyer,
            sale,
            supplier,
            purchase,
            sugar,
            coffee,
            service,
        }
    }

    fn post(&mut self, doc_type: &str, on: &str, header: Value, tables: Value) -> Id {
        self.t.post_doc(doc_type, self.org, on, header, tables)
    }

    /// Sale of `(item, qty, price with VAT)` rows under the sale contract.
    pub fn sell(&mut self, on: &str, rows: &[(Id, &str, &str)]) -> Id {
        let goods: Vec<Value> = rows
            .iter()
            .map(|(i, q, p)| json!({"item": i, "qty": q, "price": p}))
            .collect();
        let h = json!({"counterparty": self.buyer, "contract": self.sale});
        self.post("test_sale", on, h, json!({"goods": goods}))
    }

    pub fn sell_rate(&mut self, on: &str, item: Id, qty: &str, price: &str, rate: &str) -> Id {
        let h = json!({"counterparty": self.buyer, "contract": self.sale});
        self.post(
            "test_sale",
            on,
            h,
            json!({"goods": [{"item": item, "qty": qty, "price": price, "vatRate": rate}]}),
        )
    }

    pub fn return_goods(&mut self, on: &str, rows: &[(Id, &str, &str)]) -> Id {
        let goods: Vec<Value> = rows
            .iter()
            .map(|(i, q, p)| json!({"item": i, "qty": q, "price": p}))
            .collect();
        let h = json!({"counterparty": self.buyer, "contract": self.sale});
        self.post("test_return", on, h, json!({"goods": goods}))
    }

    /// Customer payment under the sale contract.
    pub fn pay(&mut self, on: &str, sum: &str) -> Id {
        let h = json!({"counterparty": self.buyer, "contract": self.sale, "amount": sum});
        self.post("test_receipt", on, h, json!({}))
    }

    pub fn refund(&mut self, on: &str, sum: &str) -> Id {
        let h = json!({"counterparty": self.buyer, "contract": self.sale, "amount": sum, "refund": true});
        self.post("test_receipt", on, h, json!({}))
    }

    pub fn buy(&mut self, on: &str, rows: &[(Id, &str, &str)]) -> Id {
        let goods: Vec<Value> = rows
            .iter()
            .map(|(i, q, p)| json!({"item": i, "qty": q, "price": p}))
            .collect();
        let h = json!({"counterparty": self.supplier, "contract": self.purchase});
        self.post("test_purchase", on, h, json!({"goods": goods}))
    }

    /// Return to the supplier of `(item, qty, price with VAT)` rows of a purchase.
    pub fn return_to_supplier(&mut self, on: &str, receipt: Id, rows: &[(Id, &str, &str)]) -> Id {
        let goods: Vec<Value> = rows
            .iter()
            .map(|(i, q, p)| json!({"item": i, "qty": q, "price": p}))
            .collect();
        let h =
            json!({"counterparty": self.supplier, "contract": self.purchase, "receipt": receipt});
        self.post("test_supplier_return", on, h, json!({"goods": goods}))
    }

    pub fn pay_supplier(&mut self, on: &str, sum: &str) -> Id {
        let h = json!({"counterparty": self.supplier, "contract": self.purchase, "amount": sum});
        self.post("test_supplier_payment", on, h, json!({}))
    }

    /// `vat.taxInvoice.generate`.
    pub fn generate(&mut self, period: &str) -> Value {
        self.t.ok(
            "vat.taxInvoice.generate",
            json!({"org": self.org, "period": period}),
        )
    }

    pub fn generate_posted(&mut self, period: &str) -> Value {
        self.t.ok(
            "vat.taxInvoice.generate",
            json!({"org": self.org, "period": period, "post": true}),
        )
    }

    /// Saves and posts a tax invoice with rows `(item, qty, price without VAT)`.
    pub fn invoice(&mut self, on: &str, rows: &[(Id, &str, &str)]) -> Value {
        let goods: Vec<Value> = rows
            .iter()
            .map(|(i, q, p)| json!({"item": i, "qty": q, "price": p}))
            .collect();
        let doc = self.t.doc_json(
            "vat.tax_invoice",
            self.org,
            on,
            json!({"counterparty": self.buyer, "contract": self.sale, "firstEvent": "SHIPMENT"}),
            json!({"goods": goods}),
        );
        self.t.save_doc(doc, true)
    }

    pub fn submit(&mut self, doc: &Value, on: &str) -> Value {
        self.t
            .ok("vat.erpn.submit", json!({"id": doc["id"], "date": on}))
    }

    /// Registers a tax invoice in ЄРПН on `on`, topping up СЕА ПДВ by its VAT the same day: an
    /// adjustment is accepted only for a registered tax invoice (Порядок ведення ЄРПН № 1246).
    pub fn register(&mut self, doc: &Value, on: &str) -> Value {
        let vat = doc["totals"]["vat"].as_str().unwrap_or("0").to_string();
        self.fund_sea(on, &vat);
        let r = self.submit(doc, on);
        assert_eq!(r["status"], "REGISTERED", "{r:#}");
        r
    }

    pub fn post_json(&mut self, id: &Value) -> Value {
        self.t.ok("doc.post", json!({"id": id}))
    }

    /// Tops up the СЕА ПДВ registration limit (ΣНакл): a transfer from a current account to a СЕА
    /// account, Dt 311 (СЕА) Ct 311 (current), funded by Dt 311 (current) Ct 401 in the same
    /// operation. A zero sum needs no top-up: a tax invoice with VAT 0,00 (a base of a few kopecks)
    /// does not reduce the limit (ПКУ п. 200-1.3), and a manual operation without an amount is
    /// rejected, so nothing is posted.
    pub fn fund_sea(&mut self, on: &str, sum: &str) {
        if sum.parse::<Amount>().is_ok_and(|a| a.is_zero()) {
            return;
        }
        let current = self
            .t
            .bank_account(self.org, "Поточний", "UAH", json!({"kind": "CURRENT"}));
        let sea = self
            .t
            .bank_account(self.org, "СЕА ПДВ", "UAH", json!({"kind": "VAT"}));
        let mut op = self.t.doc_json(
            "manual_operation",
            self.org,
            on,
            json!({}),
            // The current account gets the money first, because a bank account does not go below
            // zero (the money register of the manual operation).
            json!({"entries": [
                {"dr": "311", "drSub1": current, "cr": "401", "amount": sum},
                {"dr": "311", "drSub1": sea, "cr": "311", "crSub1": current, "amount": sum}
            ]}),
        );
        op["comment"] = json!("Поповнення електронного рахунку ПДВ");
        self.t.save_doc(op, true);
    }

    /// The accountant's manual operation dated `on` with `entries` (rows of the table
    /// `entries` of `manual_operation`) and `comment`.
    pub fn manual(&mut self, on: &str, comment: &str, entries: Value) -> Id {
        let mut op = self.t.doc_json(
            "manual_operation",
            self.org,
            on,
            json!({}),
            json!({ "entries": entries }),
        );
        op["comment"] = json!(comment);
        id(&self.t.save_doc(op, true)["id"])
    }

    /// Books the VAT of a goods shipment for which the test records no document of the event: the
    /// manual operation Дт 702 Кт 641 (ПДВ) `vat` dated `on`. A tax invoice (or an increasing
    /// adjustment) keyed in by hand books nothing: the document of the event or the accountant's
    /// operation books the liability (ПКУ п. 187.1).
    pub fn shipment_vat(&mut self, on: &str, vat: &str) -> Id {
        let tax = self.t.by_code("tax", "vat");
        self.manual(
            on,
            "ПДВ з відвантаження товарів",
            // The role names the line of the return: a manual entry is not read from its
            // correspondence.
            json!([{"dr": "702", "cr": "641", "crSub1": tax, "amount": vat, "vatRole": "LIABILITY"}]),
        )
    }

    pub fn net(&self, account: &str, on: &str) -> Amount {
        self.t.net(self.org, account, on)
    }
}

/// Creates a VAT-payer counterparty.
pub fn vat_payer(t: &mut TestApp, name: &str, edrpou: &str, ipn: &str) -> Id {
    t.catalog(
        "counterparty",
        name,
        json!({"kind": "LEGAL", "edrpou": edrpou, "ipn": ipn, "vatPayer": true}),
    )
}

/// Amount from a JSON string value.
pub fn amt(v: &Value) -> Amount {
    match v.as_str() {
        Some(s) => amount(s),
        None => panic!("not an amount: {v}"),
    }
}

/// Id from a JSON string value.
pub fn id(v: &Value) -> Id {
    Id::parse(v.as_str().expect("id string")).expect("valid id")
}

/// `(dr, cr, amount)` triples of a document.
pub fn triples(t: &TestApp, doc: Id) -> Vec<(String, String, Amount)> {
    t.entry_triples(doc)
}
