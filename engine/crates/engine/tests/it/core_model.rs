//! The engine core: subconto by kind, red storno end to end, correspondence with subconto of
//! both sides and source filters, the warnings channel, `meta.sections`, preferences, wizard
//! drafts and `org.create`, a module calculator watching the core `cash` register, a module
//! periodic register keyed by a core catalog and the closing step registry through RPC.
//!
//! Expected numbers are computed by hand in the comments.

use engine::closing::order_violations;
use engine::prelude::*;
use engine::testing::TestFields;
use engine::testing::{FnDocument, TestApp, amount, date};
use pretty_assertions::assert_eq;

fn id_of(v: &Value) -> Id {
    Id::parse(v["id"].as_str().expect("id")).expect("valid id")
}

fn row_by_account<'a>(tb: &'a ReportResult, code: &str) -> Option<&'a ReportRow> {
    fn walk<'a>(rows: &'a [ReportRow], code: &str) -> Option<&'a ReportRow> {
        for r in rows {
            if r.cells.get("account").and_then(Value::as_str) == Some(code) {
                return Some(r);
            }
            if let Some(f) = walk(&r.children, code) {
                return Some(f);
            }
        }
        None
    }
    walk(&tb.rows, code)
}

fn cell(r: &ReportRow, key: &str) -> Amount {
    r.cells
        .get(key)
        .and_then(Value::as_str)
        .map(|s| s.parse().expect("amount"))
        .unwrap_or(Amount::ZERO)
}

// ---------------------------------------------------------------------------------------------
// subconto by kind

#[test]
fn subconto_is_filled_by_kind_not_by_position() {
    let mut t = TestApp::builder()
        .configure(|m| {
            m.document(FnDocument::new(
                DocumentTypeMeta::new("test_by_kind", "Тест", "Тести", "test")
                    .field(FieldMeta::reference("cp", "Контрагент", "counterparty").required())
                    .field(FieldMeta::reference("contract", "Договір", "contract").required())
                    .field(FieldMeta::reference("item", "Номенклатура", "item").required())
                    .field(FieldMeta::reference("wh", "Склад", "warehouse").required()),
                |ctx, doc| {
                    let chart = ctx.chart()?;
                    let cp = doc.header.req_id("cp", "")?;
                    let contract = doc.header.req_id("contract", "")?;
                    let item = doc.header.req_id("item", "")?;
                    let wh = doc.header.req_id("wh", "")?;
                    let fees = ctx.require_catalog_by_code("expense_item", "bank_fees")?.id;
                    let mut set = MovementSet::new();
                    // A superset of subconto in arbitrary order: each account takes only the ones
                    // it has.
                    let all = [
                        ("warehouse", wh),
                        ("contract", contract),
                        ("expense_item", fees),
                        ("item", item),
                        ("counterparty", cp),
                        ("division", Id::from_u128(9)),
                    ];
                    set.entry(
                        GlEntry::new("361", "702", Amount::from_int(120))
                            .dr_by_kind(&chart, all)
                            .cr_by_kind(&chart, all),
                    );
                    set.entry(
                        GlEntry::new("92", "631", Amount::from_int(5))
                            .dr_by_kind(&chart, all)
                            .cr_by_kind(&chart, all),
                    );
                    set.cost(
                        CostingRequest::new(
                            engine::typed::Ref::new(wh),
                            engine::typed::Ref::new(item),
                            Qty::from_int(1),
                            "902",
                        )
                        .dr_by_kind(&chart, all),
                    );
                    Ok(set)
                },
            ));
        })
        .build();
    let org = t.org("ТОВ «Тест»");
    let cp = t.counterparty("Альфа");
    let contract = t.contract(org, engine::typed::Ref::new(cp), "SALE");
    let item = t.goods("Цукор");
    let wh = t.warehouse("Склад");
    let fees = t.by_code("expense_item", "bank_fees");
    let id = t.post_doc(
        "test_by_kind",
        org,
        "2026-03-10",
        json!({"cp": cp, "contract": contract, "item": item, "wh": wh}),
        json!({}),
    );
    let e = t.entries(id);
    let s = |v: Id| Some(v.to_string());
    // 361 = [counterparty, contract], 702 = [item]
    assert_eq!(e[0].entry.dr_sub, [s(cp), s(contract), None]);
    assert_eq!(e[0].entry.cr_sub, [s(item), None, None]);
    // 92 = [expense_item]; 631 = [counterparty, contract]
    assert_eq!(e[1].entry.dr_sub, [s(fees), None, None]);
    assert_eq!(e[1].entry.cr_sub, [s(cp), s(contract), None]);
    let req = t.read(|ctx| ctx.recorder_costing_requests(&id));
    // 902 = [item]
    assert_eq!(req[0].request.dr_sub, [s(item), None, None]);
    // An unknown account places nothing; the chart check reports the account later.
    let chart = t.read(|ctx| ctx.chart());
    let none = GlEntry::new("999", "702", Amount::from_int(1)).dr_by_kind(&chart, [("item", item)]);
    assert_eq!(none.dr_sub, [None, None, None]);
}

// ---------------------------------------------------------------------------------------------
// red storno

#[test]
fn red_storno_keeps_its_side_through_gl_and_reports() {
    let mut t = TestApp::new();
    let org = t.org("ТОВ «Сторно»");
    let item = t.goods("Цукор");
    let wh = t.warehouse("Магазин");
    // Дт 902 Кт 282 −100,00 (повернення того самого дня, сторно собівартості)
    let mut doc = t.doc_json(
        "manual_operation",
        org,
        "2026-03-20",
        json!({}),
        json!({"entries": [{"dr": "902", "drSub1": item, "cr": "282", "crSub1": item, "crSub2": wh,
                            "amount": "-100", "content": "Сторно собівартості"}]}),
    );
    doc["comment"] = json!("Червоне сторно");
    let id = id_of(&t.save_doc(doc, true));
    let e = t.entries(id);
    assert_eq!(e.len(), 1);
    assert_eq!(e[0].entry.amount, amount("-100.00"));

    // In the ОСВ the negative turnover stays on its side; it does not turn into +100 on the other.
    let tb = t.trial_balance(org, "2026-03-01", "2026-03-31");
    let r902 = row_by_account(&tb, "902").expect("902 row");
    assert_eq!(cell(r902, "turnDr"), amount("-100.00"));
    assert_eq!(cell(r902, "turnCr"), Amount::ZERO);
    let r282 = row_by_account(&tb, "282").expect("282 row");
    assert_eq!(cell(r282, "turnCr"), amount("-100.00"));
    assert_eq!(cell(r282, "turnDr"), Amount::ZERO);
    // balances: 902 net = −100 (shown on the credit side of an active account), 282 net = +100
    assert_eq!(cell(r902, "closeCr"), amount("100.00"));
    assert_eq!(cell(r282, "closeDr"), amount("100.00"));
    assert_eq!(tb.total("turnDr"), amount("-100.00"));
    assert_eq!(tb.total("turnCr"), amount("-100.00"));

    // Account card: debit −100 on 902, balance runs −100.
    let card = t.report(
        "account_card",
        json!({"org": org, "from": "2026-03-01", "to": "2026-03-31", "account": "902"}),
    );
    assert_eq!(card.total("debit"), amount("-100.00"));
    assert_eq!(card.total("credit"), Amount::ZERO);
    // Account analysis: debit of 902 against 282 = −100.
    let an = t.report(
        "account_analysis",
        json!({"org": org, "from": "2026-03-01", "to": "2026-03-31", "account": "902"}),
    );
    assert_eq!(an.total("debit"), amount("-100.00"));
    // Entries journal and chess sheet.
    let j = t.report(
        "entries_journal",
        json!({"org": org, "from": "2026-03-01", "to": "2026-03-31"}),
    );
    assert_eq!(j.total("amount"), amount("-100.00"));
    let chess = t.report(
        "chess_sheet",
        json!({"org": org, "from": "2026-03-01", "to": "2026-03-31", "showSubaccounts": true}),
    );
    assert_eq!(chess.total("c282"), amount("-100.00"));
    // virtual tables
    let turns = t.read(|ctx| {
        ctx.account_turnovers(
            &org,
            &AccountQuery::new("902"),
            date("2026-03-01"),
            date("2026-03-31"),
        )
    });
    assert_eq!(turns[0].dr, amount("-100.00"));
    assert_eq!(turns[0].cr, Amount::ZERO);
    let corr = t.read(|ctx| {
        ctx.corr_turnovers_by_subconto(
            &org,
            &CorrQuery::new("282", date("2026-03-01"), date("2026-03-31")).by_subconto(2),
        )
    });
    assert_eq!(corr.len(), 1);
    assert_eq!(corr[0].corr, "902");
    assert_eq!(corr[0].cr, amount("-100.00"));
    assert_eq!(corr[0].dr, Amount::ZERO);
}

#[test]
fn storno_reduces_an_earlier_turnover_of_the_same_side() {
    let mut t = TestApp::new();
    let org = t.org("ТОВ «Сторно 2»");
    // Дт 902 Кт 283 1 000,00, then Дт 902 Кт 283 −100,00: debit turnover 902 = 900,00
    t.manual(org, "2026-03-10", &[("902", "283", "1000")]);
    t.manual(org, "2026-03-11", &[("902", "283", "-100")]);
    let tb = t.trial_balance(org, "2026-03-01", "2026-03-31");
    let r902 = row_by_account(&tb, "902").unwrap();
    assert_eq!(cell(r902, "turnDr"), amount("900.00"));
    assert_eq!(cell(r902, "closeDr"), amount("900.00"));
    let r283 = row_by_account(&tb, "283").unwrap();
    assert_eq!(cell(r283, "turnCr"), amount("900.00"));
    assert_eq!(tb.total("closeDr"), tb.total("closeCr"));
}

// ---------------------------------------------------------------------------------------------
// correspondence with subconto of both sides, positive source filter

/// `test_fx`: an entry with the given source, written on behalf of the document.
struct SourceDoc;

impl DocumentType for SourceDoc {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::new("test_src", "Тест джерела", "Тести джерела", "test")
            .field(FieldMeta::amount("amount", "Сума").required())
    }

    /// A stub: its entries on 312 / 631 imitate another module's document without the register.
    fn skips_invariants(&self) -> bool {
        true
    }
    fn post(&self, _ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let mut set = MovementSet::new();
        set.entry(
            GlEntry::new("312", "714", doc.header.get_amount("amount")?)
                .dr_cur(kernel::CurAmount::new(Amount::ZERO, kernel::Currency::USD)),
        );
        Ok(set)
    }
}

#[test]
fn corr_turnovers_by_subconto_and_sources() {
    let mut t = TestApp::builder()
        .configure(|m| {
            m.document(SourceDoc);
        })
        .build();
    let org = t.org("ТОВ «Ф3»");
    let alfa = t.counterparty("Альфа");
    let beta = t.counterparty("Бета");
    let c_alfa = t.contract(org, engine::typed::Ref::new(alfa), "SALE");
    let c_beta = t.contract(org, engine::typed::Ref::new(beta), "SALE");
    let receipts = t.by_code("cash_flow_item", "customer_receipts");
    // 311 moves the register `cash` of the core: its subconto is a bank account of the org
    let bank = t.bank_account(org, "Поточний рахунок", "UAH", json!({}));
    let mut doc = t.doc_json(
        "manual_operation",
        org,
        "2026-03-05",
        json!({}),
        json!({"entries": [
            {"dr": "311", "drSub1": bank, "drSub2": receipts, "cr": "361", "crSub1": alfa, "crSub2": c_alfa, "amount": "1000"},
            {"dr": "311", "drSub1": bank, "drSub2": receipts, "cr": "361", "crSub1": beta, "crSub2": c_beta, "amount": "500"},
            {"dr": "311", "drSub1": bank, "drSub2": receipts, "cr": "361", "crSub1": alfa, "crSub2": c_alfa, "amount": "-200"}
        ]}),
    );
    doc["comment"] = json!("Надходження від покупців");
    t.save_doc(doc, true);
    // Fx revaluation entry recorded with source "fx" (as the closing step does).
    let fx_doc = t.post_doc(
        "test_src",
        org,
        "2026-03-31",
        json!({"amount": "40"}),
        json!({}),
    );
    t.write(|ctx| {
        let d = ctx.document(&fx_doc)?;
        let rec = engine::testing::recorder(engine::typed::AnyDocRef(d.id), org, d.moment());
        engine::testing::raw(ctx).delete_gl_entries(&d.id, None, None)?;
        let mut set = MovementSet::new();
        set.entry(
            GlEntry::new("312", "714", Amount::from_int(40))
                .dr_cur(kernel::CurAmount::new(Amount::ZERO, kernel::Currency::USD)),
        );
        engine::testing::raw(ctx).write_movements(&rec, "fx", set)
    });

    let (from, to) = (date("2026-03-01"), date("2026-03-31"));
    let rows = t.read(|ctx| {
        ctx.corr_turnovers_by_subconto(
            &org,
            &CorrQuery::new("31", from, to)
                .by_subconto(2)
                .corr("36")
                .by_corr_subconto(1),
        )
    });
    // 311 by (bank, customer_receipts) against 361 by counterparty:
    // Альфа 1 000,00 − 200,00 = 800,00; Бета 500,00
    let mut got: Vec<(String, Amount)> = rows
        .iter()
        .map(|r| (r.corr_sub[0].clone().unwrap(), r.dr))
        .collect();
    got.sort();
    let mut want = vec![
        (alfa.to_string(), amount("800.00")),
        (beta.to_string(), amount("500.00")),
    ];
    want.sort();
    assert_eq!(got, want);
    assert!(
        rows.iter()
            .all(|r| r.sub[1].as_deref() == Some(receipts.to_string().as_str()))
    );
    assert!(
        rows.iter().all(|r| r.corr_sub[1].is_none()),
        "corr grouped by 1 level"
    );

    // Positive source filter: only the fx entries (Ф3 line 3410).
    let fx = t.read(|ctx| {
        ctx.corr_turnovers_by_subconto(
            &org,
            &CorrQuery::new("31", from, to).only_source("fx").by_source(),
        )
    });
    assert_eq!(fx.len(), 1);
    assert_eq!(
        (fx[0].account.as_str(), fx[0].corr.as_str()),
        ("312", "714")
    );
    assert_eq!(fx[0].source.as_deref(), Some("fx"));
    assert_eq!(fx[0].dr, amount("40.00"));
    let without_fx = t.read(|ctx| {
        ctx.corr_turnovers_by_subconto(&org, &CorrQuery::new("312", from, to).exclude_source("fx"))
    });
    assert!(without_fx.is_empty());
    let net_fx = t.read(|ctx| {
        ctx.account_net(
            &org,
            &AccountQuery::new("31").only_source("fx"),
            MomentBound::end_of_day(to),
        )
    });
    assert_eq!(net_fx, amount("40.00"));
    let entries = t.read(|ctx| {
        ctx.gl_entries(&EntryQuery {
            org: Some(org),
            sources: vec!["fx".into()],
            ..Default::default()
        })
    });
    assert_eq!(entries.len(), 1);
    let primary = t.read(|ctx| {
        ctx.gl_entries(&EntryQuery {
            org: Some(org),
            exclude_sources: vec!["fx".into()],
            ..Default::default()
        })
    });
    assert_eq!(primary.len(), 3);
}

// ---------------------------------------------------------------------------------------------
// warnings channel

struct WarnDoc;

impl DocumentType for WarnDoc {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::new("test_warn", "Документ", "Документи", "test")
            // The IBAN semantics come from the field name: the one IBAN policy applies, and it
            // reports an error.
            .field(FieldMeta::string("iban", "IBAN отримувача"))
            .field(FieldMeta::amount("amount", "Сума"))
            .table(TableMeta::new(
                "payees",
                "Отримувачі",
                vec![FieldMeta::string("code", "Код").check(FieldCheck::EdrpouOrRnokpp)],
            ))
    }
    fn check(
        &self,
        _r: &dyn engine::BoundedReads,
        doc: &Document,
        phase: engine::document::Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        if phase != engine::document::Phase::Edit {
            return Ok(());
        }
        if doc.header.get_amount("amount")? > Amount::from_int(10_000) {
            out.notice(
                engine::notice::Notice::new(
                    engine::notice::PlatformNotice::ChoiceConditionUnmet,
                    "Сума перевищує 10 000,00 — перевірте ліміт",
                )
                .at("amount"),
            );
        }
        Ok(())
    }
    fn post(&self, _ctx: &PostingCtx<'_>, _doc: &Document) -> Result<MovementSet> {
        Ok(MovementSet::new())
    }
}

#[test]
fn warnings_do_not_block_and_come_back_with_the_object() {
    let mut t = TestApp::builder()
        .configure(|m| {
            m.catalog(
                CatalogTypeMeta::new("test_payee", "Отримувач", "Отримувачі").fields(vec![
                    FieldMeta::string("edrpou", "ЄДРПОУ").check(FieldCheck::Edrpou),
                    FieldMeta::string("rnokpp", "РНОКПП").check(FieldCheck::Rnokpp),
                    FieldMeta::string("iban", "IBAN"),
                ]),
            );
            m.document(WarnDoc);
        })
        .build();
    // The IBAN is not a warning: a wrong checksum is an error of the field, naming the value.
    let e = t.err(
        "catalog.save",
        json!({"type": "test_payee", "item": {"name": "Отримувач", "data": {
            "edrpou": "34554321", "iban": "UA183000010000026007000000001"}}}),
    );
    assert_eq!(e.code, 1001);
    assert_eq!(e.data["messages"][0]["field"], "data.iban");
    assert_eq!(
        e.data["messages"].as_array().unwrap().len(),
        1,
        "one message: {}",
        e.data
    );
    assert_eq!(
        e.data["messages"][0]["message"],
        "Поле «IBAN»: IBAN «UA18 3000 0100 0002 6007 0000 0000 1»: контрольна сума не \
         збігається (ISO 13616, mod 97) — перевірте цифри"
    );
    // 34554321 has a wrong check digit, 3000000008 is right
    let v = t.ok(
        "catalog.save",
        json!({"type": "test_payee", "item": {"name": "Отримувач", "data": {
            "edrpou": "34554321", "rnokpp": "3000000008", "iban": "ua17 3000 0100 0002 6007 0000 0000 1"}}}),
    );
    let fields: Vec<&str> = v["warnings"]
        .as_array()
        .expect("warnings")
        .iter()
        .map(|w| w["field"].as_str().unwrap())
        .collect();
    assert_eq!(fields, vec!["data.edrpou"]);
    // Saved as entered; catalog.get shows the same warnings.
    let got = t.ok("catalog.get", json!({"type": "test_payee", "id": v["id"]}));
    assert_eq!(got["data"]["edrpou"], "34554321");
    assert_eq!(got["warnings"], v["warnings"]);
    // A valid item has no `warnings` key at all.
    let ok = t.ok(
        "catalog.save",
        json!({"type": "test_payee", "item": {"name": "Інший", "data": {"edrpou": "14360570",
               "iban": "UA173000010000026007000000001"}}}),
    );
    assert!(ok.get("warnings").is_none());

    // documents: metadata checks of header and rows plus the type hook; posting is not blocked
    let org = t.org("ТОВ «Попередження»");
    let doc = t.doc_json(
        "test_warn",
        org,
        "2026-03-02",
        json!({"iban": "UA173000010000026007000000001", "amount": "11000"}),
        json!({"payees": [{"code": "00032106"}, {"code": "3111111111"}]}),
    );
    let saved = t.save_doc(doc, true);
    assert_eq!(saved["status"], "POSTED");
    let w: Vec<(String, String)> = saved["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| {
            (
                w["field"].as_str().unwrap().to_string(),
                w["message"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    assert_eq!(w.len(), 2, "{w:?}");
    assert_eq!(w[0].0, "payees[1].code");
    assert!(w[0].1.starts_with("Отримувачі, рядок 2: "), "{}", w[0].1);
    assert_eq!(w[1].0, "amount");
    // A document field with the IBAN semantics gives the same error as in a catalog.
    let bad = t.doc_json(
        "test_warn",
        org,
        "2026-03-03",
        json!({"iban": "UA17300001000002600700000000", "amount": "100"}),
        json!({}),
    );
    let e = t.err("doc.save", json!({"doc": bad}));
    assert_eq!(e.code, 1001);
    let text = e.data["messages"][0]["message"].as_str().unwrap();
    assert!(
        text.contains("містить 28 знаків, а IBAN українського банку — 29 знаків"),
        "{text}"
    );
}

#[test]
fn org_check_requisites_follows_platform_ux_p2() {
    let mut t = TestApp::new();
    let ok = t.ok(
        "org.requisites.validate",
        json!({"edrpou": "14360570", "rnokpp": "3000000008", "iban": "UA253220010000026000052612345"}),
    );
    // The bank is found from the IBAN's МФО 322001, as the bank account card does on save (the
    // wizard's bank account table shows the bank).
    assert_eq!(ok, json!({"warnings": [], "bank": "АТ «Універсал Банк»"}));
    let privat = t.ok(
        "org.requisites.validate",
        json!({"iban": "UA413052990000026007000000101"}),
    );
    assert_eq!(privat["bank"], "АТ КБ «ПриватБанк»");
    let bad = t.ok(
        "org.requisites.validate",
        json!({"edrpou": "34554321", "rnokpp": "3111111111", "ipn": "123", "iban": "UA17300001000002600700000000"}),
    );
    let fields: Vec<&str> = bad["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w["field"].as_str().unwrap())
        .collect();
    assert_eq!(fields, vec!["edrpou", "rnokpp", "ipn", "iban"]);
    for code in ["00032106", "30000005", "40000081", "34554325"] {
        assert_eq!(
            t.ok("org.requisites.validate", json!({"edrpou": code})),
            json!({"warnings": []}),
            "{code}"
        );
    }
}

// ---------------------------------------------------------------------------------------------
// meta.sections

fn org_with(t: &mut TestApp, name: &str, data: Value) -> Id {
    t.catalog("organization", name, data)
}

fn visible_codes(v: &Value) -> Vec<String> {
    v.as_array()
        .unwrap()
        .iter()
        .filter(|s| s["visible"] == json!(true))
        .map(|s| s["code"].as_str().unwrap().to_string())
        .collect()
}

/// The sections «Виробництво» and «Роздріб» as mod-production and mod-retail register them. A
/// module owns its own sections, and the engine tests build no modules, so these stand-ins let the
/// 15 standard sections be checked here together with the core's.
fn module_sections(m: &mut ModuleBuilder<'_>) {
    m.menu(engine::app::Menu::section(
        SectionMeta::new(
            "production",
            "Виробництво",
            "factory",
            50,
            "production",
            AccountingArea::Stock,
            "Тестовий розділ",
        )
        .visible(Visibility::all([
            Visibility::legal_entity(),
            Visibility::flag(engine::ProfileFlag::HasProduction),
        ]))
        .hidden_hint("організація не має власного виробництва"),
    ));
    m.menu(engine::app::Menu::section(
        SectionMeta::new(
            "retail",
            "Роздріб",
            "point_of_sale",
            60,
            "retail",
            AccountingArea::Stock,
            "Тестовий розділ",
        )
        .visible(Visibility::flag(engine::ProfileFlag::HasRetail))
        .hidden_hint("організація не веде роздрібну торгівлю"),
    ));
}

#[test]
fn sections_visibility_for_the_three_demo_profiles() {
    let mut t = TestApp::builder().configure(module_sections).build();
    // «Закриття» of a ФОП
    let trade = org_with(
        &mut t,
        "ТОВ «Приклад Трейд»",
        json!({"kind": "LEGAL", "edrpou": "34554325", "ipn": "345543226591", "vatPayer": true,
               "taxSystem": "GENERAL", "hasInventory": true, "hasEmployees": true,
               "hasFixedAssets": true, "hasForeignCurrency": true, "hasProduction": false,
               "hasRetail": false}),
    );
    let production = org_with(
        &mut t,
        "ТОВ «Приклад Виробництво»",
        json!({"kind": "LEGAL", "edrpou": "43997005", "ipn": "439970026591", "vatPayer": true,
               "taxSystem": "GENERAL", "hasInventory": true, "hasEmployees": true,
               "hasFixedAssets": true, "hasForeignCurrency": true, "hasProduction": true,
               "hasRetail": false}),
    );
    let fop = org_with(
        &mut t,
        "ФОП Тестова О. І.",
        json!({"kind": "FOP", "edrpou": "3111111116", "vatPayer": false, "taxSystem": "SINGLE_3",
               "hasInventory": false, "hasEmployees": true, "hasFixedAssets": false,
               "hasForeignCurrency": false, "hasProduction": false, "hasRetail": false}),
    );
    let s_trade = t.ok("meta.sections", json!({"org": trade}));
    let s_prod = t.ok("meta.sections", json!({"org": production}));
    let s_fop = t.ok("meta.sections", json!({"org": fop}));
    assert_eq!(visible_codes(&s_trade).len(), 13);
    assert_eq!(visible_codes(&s_prod).len(), 14);
    // «Закриття» is visible to ФОП → 10 sections
    assert_eq!(
        visible_codes(&s_fop),
        vec![
            "main",
            "sales",
            "purchases",
            "cash",
            "hr",
            "payroll",
            "reporting",
            "closing",
            "catalogs",
            "admin"
        ]
    );
    let hotkeys = |v: &Value| -> Vec<(i64, String)> {
        v.as_array()
            .unwrap()
            .iter()
            .filter_map(|s| {
                s["hotkey"]
                    .as_i64()
                    .map(|h| (h, s["code"].as_str().unwrap().to_string()))
            })
            .collect()
    };
    // ФОП: Alt+4 «Банк і каса», Alt+5 «Кадри», Alt+9 «Довідники»; «Адміністрування» is reachable
    // only by mouse or Ctrl+K.
    let hk = hotkeys(&s_fop);
    assert_eq!(hk[3], (4, "cash".to_string()));
    assert_eq!(hk[4], (5, "hr".to_string()));
    assert_eq!(hk[8], (9, "catalogs".to_string()));
    assert_eq!(hk.len(), 9);
    // Трейд: Alt+1…9 are main, sales, purchases, inventory, cash, assets, hr, payroll, vat.
    let codes: Vec<String> = hotkeys(&s_trade).into_iter().map(|(_, c)| c).collect();
    assert_eq!(
        codes,
        vec![
            "main",
            "sales",
            "purchases",
            "inventory",
            "cash",
            "assets",
            "hr",
            "payroll",
            "vat"
        ]
    );
    // «Показати всі розділи»: 15 with hints for the hidden ones
    let all = t.ok("meta.sections", json!({"org": fop, "all": true}));
    let arr = all.as_array().unwrap();
    assert_eq!(arr.len(), 15);
    let assets = arr.iter().find(|s| s["code"] == "assets").unwrap();
    assert_eq!(assets["visible"], json!(false));
    // «ОЗ і НМА» is a ФОП's section too, by a flag on the card, and the hint says what to switch
    // on.
    assert_eq!(
        assets["hiddenHint"],
        "увімкніть у картці організації: «Є основні засоби і НМА»"
    );
    let vat = arr.iter().find(|s| s["code"] == "vat").unwrap();
    assert_eq!(vat["hiddenHint"], "не використовується для ФОП");
    // Engine content: opening balances in «Головне», ОСВ in «Звітність» for a legal entity only.
    let group_items = |v: &Value, section: &str, group: &str| -> Vec<String> {
        v.as_array()
            .unwrap()
            .iter()
            .find(|s| s["code"] == section)
            .and_then(|s| {
                s["groups"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|g| g["code"] == group)
                    .cloned()
            })
            .map(|g| {
                g["items"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|i| i["code"].as_str().unwrap().to_string())
                    .collect()
            })
            .unwrap_or_default()
    };
    assert_eq!(
        group_items(&s_trade, "main", "documents"),
        vec![
            "opening_balance",
            "pre_start_turnovers",
            "manual_operation",
            "tax_status"
        ]
    );
    assert!(group_items(&s_trade, "reporting", "reports").contains(&"trial_balance".to_string()));
    // ФОП keeps no general ledger: only the registers of accumulation after the
    // screen «Усі звіти»; the report builder on them is placed by its crate
    assert_eq!(
        group_items(&s_fop, "reporting", "reports"),
        vec!["reporting.allReports", "register_report"]
    );
    assert!(!group_items(&s_fop, "main", "processors").contains(&"main.policy".to_string()));
    // «Довідники» lists every catalog type.
    let catalogs = group_items(&s_fop, "catalogs", "catalogs");
    for code in [
        "organization",
        "counterparty",
        "item",
        "warehouse",
        "currency",
    ] {
        assert!(catalogs.contains(&code.to_string()), "{code}");
    }
    // Processors of modules that are not part of the build are dropped.
    assert!(group_items(&s_trade, "vat", "processors").is_empty());
    // without org: everything visible
    let any = t.ok("meta.sections", json!({}));
    assert_eq!(visible_codes(&any).len(), 15);
    assert_eq!(t.err("meta.sections", json!({"org": Id::new()})).code, 1001);
}

struct TestReport(ReportMeta);

impl Report for TestReport {
    fn meta(&self) -> ReportMeta {
        self.0.clone()
    }
    fn run(&self, _ctx: &ReadCtx<'_>, _params: &Value) -> Result<ReportResult> {
        Ok(ReportResult::new("Тест", "", vec![]))
    }
}

engine::document_kind!(TestSalesInvoice = "trade.sales_invoice");

#[test]
fn default_layout_applies_only_to_types_without_own_placements() {
    let mut t = TestApp::builder()
        .configure(|m| {
            use engine::app::{ItemRef, Menu};
            m.document(FnDocument::new(
                DocumentTypeMeta::new(
                    "trade.sales_invoice",
                    "Реалізація товарів і послуг",
                    "Реалізація товарів і послуг",
                    "test",
                ),
                |_, _| Ok(MovementSet::new()),
            ));
            // The default placement of a module's type (its `sections.rs`); the type has no
            // placement of its own, so it goes to «Продаж».
            m.menu(Menu::place(
                ItemRef::of::<TestSalesInvoice>(),
                Placement::new("sales", "documents", 20),
            ));
            // A new type placed by its module, in the section of its module.
            module_sections(m);
            m.document(FnDocument::new(
                DocumentTypeMeta::new("retail_z_report", "Z-звіт", "Z-звіти", "test"),
                |_, _| Ok(MovementSet::new()),
            ))
            .place("retail", 10);
            // An existing code placed by the handle of its verb: the default is not added.
            m.report(TestReport(ReportMeta::new(
                "settlements",
                "Стан розрахунків",
                "test",
            )))
            .place("sales", 5);
            // A default placement for a type that declares its own placement is replaced.
            m.menu(Menu::place(
                ItemRef::report("settlements"),
                Placement::new("purchases", "reports", 10)
                    .label("Стан розрахунків з постачальниками")
                    .params_preset(json!({"side": "SUPPLIER"})),
            ));
            m.menu(engine::app::Menu::processor(
                ProcessorMeta::new("test.proc", "Обробка", "sales", 10).route("/x"),
            ));
            m.menu(engine::app::Menu::processor(
                ProcessorMeta::new("test.nomethod", "Без методу", "sales", 20)
                    .method("missing.method"),
            ));
        })
        .build();
    let org = t.catalog(
        "organization",
        "ТОВ «Роздріб»",
        json!({"kind": "LEGAL", "edrpou": "14360570", "taxSystem": "GENERAL", "hasRetail": true}),
    );
    let s = t.ok("meta.sections", json!({"org": org}));
    let section = |code: &str| {
        s.as_array()
            .unwrap()
            .iter()
            .find(|x| x["code"] == code)
            .unwrap()
            .clone()
    };
    let sales = section("sales");
    let docs = &sales["groups"][0];
    assert_eq!(docs["code"], "documents");
    assert_eq!(docs["items"][0]["code"], "trade.sales_invoice");
    assert_eq!(docs["items"][0]["create"], json!(true));
    let reports = sales["groups"]
        .as_array()
        .unwrap()
        .iter()
        .find(|g| g["code"] == "reports")
        .unwrap();
    // `settlements` has only its own placement; the core's «Відомість 3.1» stays.
    let settlements: Vec<&Value> = reports["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["code"] == "settlements")
        .collect();
    assert_eq!(settlements.len(), 1, "own placement only");
    assert_eq!(settlements[0]["label"], "Стан розрахунків");
    assert_eq!(settlements[0]["params"], Value::Null);
    assert!(
        reports["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["code"] == "register_356" && i["params"] == json!({"form": "V3_1"}))
    );
    let procs = sales["groups"]
        .as_array()
        .unwrap()
        .iter()
        .find(|g| g["code"] == "processors")
        .unwrap();
    let codes: Vec<&str> = procs["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["code"].as_str().unwrap())
        .collect();
    assert_eq!(codes, vec!["test.proc"]);
    let purchases = section("purchases");
    assert!(
        purchases["groups"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|g| g["code"] == "reports")
            .flat_map(|g| g["items"].as_array().unwrap())
            .all(|i| i["code"] != "settlements"),
        "the default purchases placement of `settlements` was replaced by the module's own"
    );
    assert_eq!(
        section("retail")["groups"][0]["items"][0]["code"],
        "retail_z_report"
    );
    assert!(
        t.app.unplaced_types().is_empty(),
        "{:?}",
        t.app.unplaced_types()
    );
}

#[test]
fn placements_must_name_registered_sections() {
    let result = engine::App::builder()
        .platform(engine::EngineModule)
        .module(BadPlacement)
        .build();
    let Err(e) = result else { panic!("must fail") };
    assert!(
        e.to_string()
            .contains("section `nowhere` is not registered"),
        "{e}"
    );
}

struct BadPlacement;

impl Module for BadPlacement {
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new("bad", "bad")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
            .of_tests()
    }
    fn register(&self, m: &mut engine::ModuleBuilder<'_>) {
        m.catalog(CatalogTypeMeta::new("bad_item", "Х", "Х"))
            .place("nowhere", 1);
    }
}

// ---------------------------------------------------------------------------------------------
// preferences, drafts, org.create

#[test]
fn ui_prefs_and_setup_drafts_through_rpc() {
    let mut t = TestApp::new();
    let org = t.org("ТОВ «Налаштування»");
    assert_eq!(t.ok("ui.prefs.get", json!({})), json!({"values": {}}));
    let set = t.ok(
        "ui.prefs.set",
        json!({"values": {"selectedOrg": org, "workingPeriod": "2025-12", "showAllSections": true,
                          "reportVariants.trial_balance": {"bySubconto": 1}}}),
    );
    assert_eq!(set["values"]["workingPeriod"], "2025-12");
    let only = t.ok("ui.prefs.get", json!({"keys": ["workingPeriod"]}));
    assert_eq!(only, json!({"values": {"workingPeriod": "2025-12"}}));
    let e = t.err(
        "ui.prefs.set",
        json!({"values": {"workingPeriod": "грудень", "selectedOrg": "x"}}),
    );
    assert_eq!(e.code, 1001);
    assert_eq!(e.data["messages"].as_array().unwrap().len(), 2);
    t.ok("ui.prefs.set", json!({"values": {"showAllSections": null}}));
    assert!(
        t.ok("ui.prefs.get", json!({}))["values"]
            .get("showAllSections")
            .is_none()
    );

    assert_eq!(t.ok("setup.draft.get", json!({}))["draft"], Value::Null);
    t.ok(
        "setup.draft.set",
        json!({"draft": {"step": 4, "kind": "LEGAL"}}),
    );
    let d = t.ok("setup.draft.get", json!({}));
    assert_eq!(d["key"], "new_org");
    assert_eq!(d["draft"], json!({"step": 4, "kind": "LEGAL"}));
    assert!(d["updatedAt"].is_string());
    t.ok("setup.draft.set", json!({"draft": null}));
    assert_eq!(t.ok("setup.draft.get", json!({}))["draft"], Value::Null);
}

/// The draft of the wizard (fictitious companies and codes with valid check digits).
fn p3_draft(capital_44: &str) -> Value {
    json!({
        "kind": "LEGAL",
        "organization": {"name": "Моя тестова ТОВ", "fullName": "ТОВАРИСТВО З ОБМЕЖЕНОЮ ВІДПОВІДАЛЬНІСТЮ «МОЯ ТЕСТОВА»",
                         "edrpou": "14360570", "koatuu": "8036100000", "ipn": "143605726591", "vatPayer": true, "taxSystem": "GENERAL",
                         "address": "м. Київ, вул. Тестова, 1", "reportingFramework": "SMALL"},
        "profile": {"hasInventory": true, "hasEmployees": false, "hasFixedAssets": false},
        "policy": {"inventoryMethod": "FIFO"},
        "accountingStartDate": "2026-01-01",
        "bankAccounts": [{"iban": "UA173000010000026007000000001", "kind": "CURRENT"}],
        "balances": {
            "cash": [{"kind": "CASH", "amount": "5000"},
                     {"kind": "BANK", "bankAccount": "UA173000010000026007000000001", "amount": "120000"}],
            "customers": [{"counterparty": {"name": "ТОВ «Альфа»", "edrpou": "00032106"}, "debt": "30000"},
                          {"counterparty": {"name": "ТОВ «Гамма»", "edrpou": "30000005"}, "advance": "12000", "advanceVat": "2000"}],
            "suppliers": [{"counterparty": {"name": "ТОВ «Бета»", "edrpou": "40000081"}, "debt": "25000"}],
            "stock": [{"item": {"name": "Цукор білий", "unit": "kg"}, "qty": "1000", "amount": "50000"}],
            "accounts": [{"account": "401", "cr": "100000"}, {"account": "441", "cr": capital_44}]
        },
        "lockOpening": true
    })
}

#[test]
fn org_setup_creates_everything_atomically_p3() {
    let mut t = TestApp::new();
    let r = t.ok("org.create", json!({"draft": p3_draft("70000")}));
    assert_eq!(r["warnings"], json!([]), "{}", r["warnings"]);
    let org = Id::parse(r["org"].as_str().unwrap()).unwrap();
    // The opening balances and the first «Податковий статус» (for every organization).
    assert_eq!(r["documents"].as_array().unwrap().len(), 2);
    let doc = Id::parse(r["documents"][0].as_str().unwrap()).unwrap();
    // Дт 00 = 12 000 + 25 000 + 100 000 + 70 000 = 207 000; Кт 00 = 5 000 + 120 000 + 30 000
    // + 2 000 + 50 000 = 207 000 → difference 0
    assert_eq!(
        r["balance"],
        json!({"dr": "207000.00", "cr": "207000.00", "difference": "0.00"})
    );

    let d = t.doc(doc);
    assert_eq!(d.date, date("2025-12-31"));
    assert!(d.is_posted());
    let mut triples = t.entry_triples(doc);
    triples.sort();
    let mut want: Vec<(String, String, Amount)> = [
        ("301", "00", "5000"),
        ("311", "00", "120000"),
        ("361", "00", "30000"),
        ("00", "681", "12000"),
        ("643", "00", "2000"),
        ("00", "631", "25000"),
        ("281", "00", "50000"),
        ("00", "401", "100000"),
        ("00", "441", "70000"),
    ]
    .iter()
    .map(|(d, c, a)| (d.to_string(), c.to_string(), amount(a)))
    .collect();
    want.sort();
    assert_eq!(triples, want);
    // The stock entry carries a quantity of 1 000,000 kg.
    let stock_entry = t
        .entries(doc)
        .into_iter()
        .find(|e| e.entry.dr == "281")
        .unwrap();
    assert_eq!(stock_entry.entry.dr_qty, Some("1000".parse().unwrap()));

    // ОСВ на 31.12.2025: 00 has no balance, totals 207 000,00 each side
    let tb = t.trial_balance(org, "2025-12-01", "2025-12-31");
    assert_eq!(tb.total("closeDr"), amount("207000.00"));
    assert_eq!(tb.total("closeCr"), amount("207000.00"));
    assert!(
        row_by_account(&tb, "00")
            .is_none_or(|r| cell(r, "closeDr").is_zero() && cell(r, "closeCr").is_zero())
    );
    for (acc, dr, cr) in [
        ("281", "50000", "0"),
        ("301", "5000", "0"),
        ("311", "120000", "0"),
        ("361", "30000", "0"),
        ("401", "0", "100000"),
        ("441", "0", "70000"),
        ("631", "0", "25000"),
        ("643", "2000", "0"),
        ("681", "0", "12000"),
    ] {
        let row = row_by_account(&tb, acc).unwrap_or_else(|| panic!("{acc}"));
        assert_eq!(
            (cell(row, "closeDr"), cell(row, "closeCr")),
            (amount(dr), amount(cr)),
            "{acc}"
        );
    }
    // Registers: cash 5 000 + 120 000; settlements Альфа +30 000, Гамма −12 000, Бета +25 000;
    // stock 1 000 kg / 50 000.
    let at = MomentBound::end_of_day(date("2025-12-31"));
    let cash = t.read(|ctx| ctx.balance_total("cash", &org, at, &DimFilter::new()));
    assert_eq!(cash.amount("amount").unwrap(), amount("125000.00"));
    let cust = t.read(|ctx| {
        ctx.balance_total(
            "settlements",
            &org,
            at,
            &DimFilter::new().eq("side", "CUSTOMER"),
        )
    });
    assert_eq!(cust.amount("amount").unwrap(), amount("18000.00")); // 30 000 − 12 000
    let supp = t.read(|ctx| {
        ctx.balance_total(
            "settlements",
            &org,
            at,
            &DimFilter::new().eq("side", "SUPPLIER"),
        )
    });
    assert_eq!(supp.amount("amount").unwrap(), amount("25000.00"));
    let stock = t.read(|ctx| ctx.balance_total("stock", &org, at, &DimFilter::new()));
    assert_eq!(stock.qty("qty").unwrap(), "1000".parse().unwrap());
    assert_eq!(stock.amount("amount").unwrap(), amount("50000.00"));

    // Policy from the start date, lock on the opening date, preferences, cleared draft.
    let policy = t.ok("policy.get", json!({"org": org, "date": "2026-01-01"}));
    assert_eq!(policy["validFrom"], "2026-01-01");
    assert_eq!(policy["inventoryMethod"], "FIFO");
    assert_eq!(
        t.ok("period.lock.get", json!({"org": org}))["lockDate"],
        "2025-12-31"
    );
    let prefs = t.ok("ui.prefs.get", json!({}));
    assert_eq!(prefs["values"]["workingPeriod"], "2026-01");
    assert_eq!(prefs["values"]["selectedOrg"], json!(org));
    let o = t.ok("catalog.get", json!({"type": "organization", "id": org}));
    assert_eq!(o["data"]["kind"], "LEGAL");
    assert_eq!(o["data"]["hasInventory"], json!(true));
    assert_eq!(o["data"]["accountingStartDate"], "2026-01-01");
    // The composition of the financial statements is a field of the organization.
    assert_eq!(o["data"]["reportingFramework"], "SMALL");
    let created: Vec<&str> = r["created"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["type"].as_str().unwrap())
        .collect();
    for ty in [
        "organization",
        "bank_account",
        "cash_desk",
        "warehouse",
        "counterparty",
        "contract",
        "item",
        "opening_balance",
    ] {
        assert!(created.contains(&ty), "{ty}: {created:?}");
    }
}

#[test]
fn org_setup_reports_unbalanced_opening_p3_error_variant() {
    let mut t = TestApp::new();
    // 68 750 instead of 70 000 on 44: Кт 00 = 207 000, Дт 00 = 205 750 → debit balances exceed
    // credit balances by 1 250,00 and account 00 keeps a CREDIT balance of 1 250,00
    let r = t.ok("org.create", json!({"draft": p3_draft("68750")}));
    let msgs: Vec<&str> = r["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w["message"].as_str().unwrap())
        .collect();
    assert_eq!(
        msgs,
        vec![
            "Залишки не збалансовані: дебет більше на 1 250,00. Перевірте капітал (40, 44)",
            "Сальдо рахунку 00 — 1 250,00 (Кт)",
        ]
    );
    assert_eq!(r["balance"]["difference"], "1250.00");
    let org = Id::parse(r["org"].as_str().unwrap()).unwrap();
    assert_eq!(t.net(org, "00", "2025-12-31"), amount("-1250.00"));
}

#[test]
fn org_setup_validates_the_draft_and_rolls_back_everything() {
    let mut t = TestApp::new();
    let mut bad = p3_draft("70000");
    bad["accountingStartDate"] = json!("2026-01-15");
    bad["organization"]["name"] = json!("");
    bad["balances"]["customers"][0]["debt"] = json!("-5");
    bad["subaccounts"] = json!([{"code": "3611", "parent": "361", "name": "Покупці — опт"}]);
    let e = t.err("org.create", json!({"draft": bad}));
    assert_eq!(e.code, 1001);
    let fields: Vec<&str> = e.data["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["field"].as_str().unwrap())
        .collect();
    // The input check (no database) reports all its errors at once.
    for f in [
        "draft.organization.name",
        "draft.accountingStartDate",
        "draft.balances.customers[0].debt",
    ] {
        assert!(fields.contains(&f), "{f}: {fields:?}");
    }
    // The place in the database's chart comes in the next response, once the input is correct (the
    // database check runs after the format errors); again, nothing is created.
    let mut chart = p3_draft("70000");
    chart["subaccounts"] = json!([{"code": "3611", "parent": "361", "name": "Покупці — опт"}]);
    let e = t.err("org.create", json!({"draft": chart}));
    assert_eq!(e.code, 1001);
    let fields: Vec<&str> = e.data["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["field"].as_str().unwrap())
        .collect();
    assert_eq!(fields, ["draft.subaccounts[0].parent"], "{fields:?}");
    // An error found by a later step (an unknown unit of an inline item, step 60) rolls back the
    // organization, bank account, cash desk and warehouse that the earlier steps created.
    let mut late = p3_draft("70000");
    late["balances"]["stock"][0]["item"]["unit"] = json!("барель");
    let e = t.err("org.create", json!({"draft": late}));
    assert_eq!(e.code, 1001);
    assert_eq!(
        e.data["messages"][0]["field"],
        "draft.balances.stock[0].item.unit"
    );
    let orgs = t.ok("catalog.list", json!({"type": "organization"}));
    assert_eq!(orgs["total"], 0, "nothing was created");
    assert_eq!(t.ok("doc.list", json!({}))["total"], 0);
}

#[test]
fn org_setup_warns_about_requisites_and_advance_vat_and_adds_subaccounts() {
    let mut t = TestApp::new();
    let mut d = p3_draft("70000");
    d["organization"]["edrpou"] = json!("34554321"); // wrong check digit
    d["balances"]["customers"][1]["advanceVat"] = json!("1900"); // ≠ 12 000 × 20/120
    // Кт 00 = 5 000 + 120 000 + 30 000 + 1 900 + 50 000 = 206 900; with 44 = 69 900:
    // Дт 00 = 12 000 + 25 000 + 100 000 + 69 900 = 206 900 → balanced, only the VAT warning
    d["balances"]["accounts"][1]["cr"] = json!("69900");
    // A new leaf next to 371…377 (37 already has sub-accounts, so no leaf turns into a group); 370
    // is a code that Інструкція № 291 leaves free (379 is «Розрахунки за операціями з
    // деривативами»).
    d["subaccounts"] = json!([{"code": "370", "parent": "37", "name": "Розрахунки з іншими дебіторами за договорами"}]);
    let r = t.ok("org.create", json!({"draft": d}));
    let w: Vec<(&str, &str)> = r["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| (w["field"].as_str().unwrap(), w["message"].as_str().unwrap()))
        .collect();
    assert!(
        w.iter()
            .any(|(f, m)| *f == "draft.organization.edrpou" && m.contains("контрольний розряд")),
        "{w:?}"
    );
    assert!(
        w.iter()
            .any(|(f, m)| *f == "draft.balances.customers[1].advanceVat"
                && m.contains("ПДВ з авансу 1 900,00 не дорівнює 12 000,00 × 20/120 = 2 000,00")),
        "{w:?}"
    );
    assert_eq!(w.len(), 2, "{w:?}");
    let acc = t.ok("meta.accounts", json!({"search": "370"}));
    assert_eq!(acc[0]["code"], "370");
    assert_eq!(acc[0]["parentCode"], "37");
    assert_eq!(acc[0]["kind"], "AP");
}

// ---------------------------------------------------------------------------------------------
// a module calculator watching the core `cash` register

/// A ФОП income book: every money receipt becomes a row in the module's own register, under the
/// recorder of the cash movement, with `source = fop.income`.
struct IncomeBook;

impl Calculator for IncomeBook {
    fn code(&self) -> &str {
        "fop.income"
    }
    fn watches(&self) -> &[&str] {
        &["cash"]
    }

    fn writes(&self) -> Writes {
        Writes {
            registers: &["test_income_book"],
            ..Writes::NOTHING
        }
    }
    fn recalc(
        &self,
        tx: &mut DerivedTx<'_, '_>,
        org: &Id,
        _keys: &[DimKey],
        from: Moment,
    ) -> Result<()> {
        let after = MomentBound::Before(from);
        for m in tx.movements(
            &MovementQuery::new("test_income_book", *org)
                .after(after)
                .source(self.code()),
        )? {
            tx.delete_movements(&m.recorder_id, Some(m.line_no))?;
        }
        for m in tx.movements(
            &MovementQuery::new("cash", *org)
                .after(after)
                .source("primary"),
        )? {
            if m.sign < 0 {
                continue;
            }
            let rec = m.recorder();
            let mv = RegMovement::receipt("test_income_book")
                .dim("kind", "cash.receipt")
                .amount("amount", m.row.amount("amount")?)
                .line(m.line_no);
            tx.insert_movement(&rec, &mv)?;
        }
        Ok(())
    }
}

fn income_app() -> TestApp {
    TestApp::builder()
        .configure(|m| {
            m.register(
                RegisterDef::turnover("test_income_book", "Книга обліку доходів")
                    .dim("kind", "Вид", None)
                    .resource("amount", "Сума", ResourceKind::Amount),
            );
            m.calculator(IncomeBook);
            m.document(FnDocument::new(
                DocumentTypeMeta::new("test_cash_in", "Надходження", "Надходження", "test")
                    .field(FieldMeta::amount("amount", "Сума").required()),
                |_ctx, doc| {
                    let a = doc.header.get_amount("amount")?;
                    let mut set = MovementSet::new();
                    set.movement(
                        RegMovement::receipt("cash")
                            .dim("kind", "CASH")
                            .dim("account", Id::from_u128(1))
                            .dim("currency", "UAH")
                            .amount("amount", a)
                            .amount("curAmount", a),
                    );
                    set.entry(GlEntry::new("301", "702", a));
                    Ok(set)
                },
            ));
        })
        .build()
}

#[test]
fn module_calculator_follows_the_core_cash_register() {
    let mut t = income_app();
    let org = t.org("ФОП Іваненко");
    let d1 = t.post_doc(
        "test_cash_in",
        org,
        "2026-02-03",
        json!({"amount": "1500"}),
        json!({}),
    );
    let d2 = t.post_doc(
        "test_cash_in",
        org,
        "2026-02-10",
        json!({"amount": "700"}),
        json!({}),
    );
    let book = |t: &TestApp| {
        t.read(|ctx| ctx.movements(&MovementQuery::new("test_income_book", org)))
            .into_iter()
            .map(|m| {
                (
                    m.recorder_id,
                    m.source.to_string(),
                    m.row.amount("amount").unwrap(),
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        book(&t),
        vec![
            (d1, "fop.income".to_string(), amount("1500.00")),
            (d2, "fop.income".to_string(), amount("700.00")),
        ]
    );
    // Repost with another amount: the derived row follows.
    let mut doc = t.ok("doc.get", json!({"id": d1}));
    doc["header"]["amount"] = json!("1600");
    t.ok("doc.save", json!({"doc": doc, "post": true}));
    assert_eq!(book(&t)[0].2, amount("1600.00"));
    // unpost: the derived row of that recorder disappears (deleted with the recorder)
    t.ok("doc.unpost", json!({"id": d2}));
    assert_eq!(
        book(&t),
        vec![(d1, "fop.income".to_string(), amount("1600.00"))]
    );
    let total = t.read(|ctx| {
        ctx.turnovers(
            "test_income_book",
            &org,
            date("2026-02-01"),
            date("2026-02-28"),
            &DimFilter::new(),
            &[],
            Periodicity::Month,
        )
    });
    assert_eq!(
        total[0].receipt.amount("amount").unwrap(),
        amount("1600.00")
    );
}

// ---------------------------------------------------------------------------------------------
// a module's own periodic register keyed by a core catalog

#[test]
fn module_periodic_register_keyed_by_a_core_catalog() {
    let mut t = TestApp::builder()
        .configure(|m| {
            // The module declares its register (a record of an undeclared one is refused, D11).
            m.register(
                engine::InfoRegisterDef::new("production.division_settings", "Налаштування підрозділу (тест)", engine::Overlap::Exclusive, engine::typed::DataClass::ClosingInput)
                    .org_scoped()
                    .dim("division", "Підрозділ", Some("warehouse"))
                    .value(FieldMeta::decimal("normalCapacity", "Нормальна потужність"))
                    .value(FieldMeta::int("closingLevel", "Рівень закриття")),
            );
            m.document(FnDocument::new(
                DocumentTypeMeta::new("test_settings", "Налаштування підрозділу", "Налаштування", "test")
                    .field(FieldMeta::reference("unit", "Підрозділ", "warehouse").required())
                    .field(FieldMeta::decimal("capacity", "Нормальна потужність").required()),
                |ctx, doc| {
                    let unit = doc.header.req_id("unit", "")?;
                    let mut set = MovementSet::new();
                    set.info(InfoWrite {
                        register: "production.division_settings".into(),
                        org: Some(ctx.org()),
                        period: doc.date,
                        dims: vec![unit.to_string()],
                        value: json!({"normalCapacity": doc.header.get_str("capacity").unwrap(), "closingLevel": 1}),
                    });
                    Ok(set)
                },
            ));
        })
        .build();
    let org = t.org("ТОВ «Виробник»");
    // A core catalog item stands in for `division`.
    let shop = t.warehouse("Цех № 1");
    let other = t.warehouse("Цех № 2");
    let d1 = t.post_doc(
        "test_settings",
        org,
        "2026-01-01",
        json!({"unit": shop, "capacity": "1000"}),
        json!({}),
    );
    t.post_doc(
        "test_settings",
        org,
        "2026-04-01",
        json!({"unit": shop, "capacity": "1200"}),
        json!({}),
    );
    t.post_doc(
        "test_settings",
        org,
        "2026-01-01",
        json!({"unit": other, "capacity": "50"}),
        json!({}),
    );
    let shop_s = shop.to_string();
    let at = |t: &TestApp, d: &str| {
        t.read(|ctx| {
            ctx.slice_last(
                "production.division_settings",
                Some(&org),
                date(d),
                &[shop_s.as_str()],
            )
        })
        .map(|r| r.value["normalCapacity"].as_str().unwrap().to_string())
    };
    assert_eq!(at(&t, "2025-12-31"), None);
    assert_eq!(at(&t, "2026-03-31").as_deref(), Some("1000"));
    assert_eq!(at(&t, "2026-04-01").as_deref(), Some("1200"));
    let history = t.read(|ctx| {
        ctx.info_history(
            "production.division_settings",
            Some(&org),
            &[shop_s.as_str()],
        )
    });
    assert_eq!(history.len(), 2);
    assert_eq!(history[0].dims[0].as_deref(), Some(shop_s.as_str()));
    // Unposting removes the record of that document only.
    t.ok("doc.unpost", json!({"id": d1}));
    assert_eq!(at(&t, "2026-03-31"), None);
    assert_eq!(at(&t, "2026-04-30").as_deref(), Some("1200"));
}

// ---------------------------------------------------------------------------------------------
// closing step registry through RPC

struct Step(&'static str, u32, &'static [&'static str]);

impl ClosingStep for Step {
    fn version(&self) -> u32 {
        1
    }
    fn code(&self) -> &str {
        self.0
    }
    fn label(&self) -> &str {
        self.0
    }
    fn order(&self) -> u32 {
        self.1
    }
    fn scope(&self) -> StepScope {
        StepScope::EveryMonth
    }
    fn posts_to(&self) -> &[&str] {
        self.2
    }
    fn run(&self, _: &mut StepCtx<'_, '_>, _: &Id, _: Period) -> Result<StepOutcome> {
        Ok(StepOutcome::skipped())
    }
}

struct Fop;
impl Module for Fop {
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new("fop", "fop")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
            .of_tests()
    }
    fn register(&self, m: &mut engine::ModuleBuilder<'_>) {
        m.closing_step(Step("fop.single_tax", 64, &["949", "641"]));
        m.closing_step(Step("fop.income_check", 15, &[]));
    }
}

struct Closing;
impl Module for Closing {
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new("closing", "closing")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
            .of_tests()
    }
    // The general steps (period checks, 7/9 → 79, 98 → 79, 79 → 44, final checks) are the core's.
    fn register(&self, m: &mut engine::ModuleBuilder<'_>) {
        m.closing_step(Step("profit_tax", 80, &["98", "641"]));
    }
}

struct Cash;
impl Module for Cash {
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new("cash", "cash")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
            .of_tests()
    }
    fn register(&self, m: &mut engine::ModuleBuilder<'_>) {
        m.closing_step(Step("cash.control", 5, &[]));
    }
}

#[test]
fn closing_registry_is_sorted_and_available_through_rpc() {
    let mut t = TestApp::builder()
        .module(Fop)
        .module(Closing)
        .module(Cash)
        .build();
    let steps = t.ok("meta.closingSteps", json!({}));
    let list: Vec<(String, u64)> = steps
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            (
                s["code"].as_str().unwrap().to_string(),
                s["order"].as_u64().unwrap(),
            )
        })
        .collect();
    // Sorted by order, not by the module order (the orders are unique, `App::build`).
    assert_eq!(
        list,
        vec![
            ("cash.control".to_string(), 5),
            // The core's general closing steps.
            ("period_checks".to_string(), 6),
            ("class8_writeoff".to_string(), 8),
            // The core's revaluation of monetary items (service «Валюта»).
            ("fx_revaluation".to_string(), 10),
            ("fop.income_check".to_string(), 15),
            ("fop.single_tax".to_string(), 64),
            ("close_income_expense".to_string(), 70),
            ("profit_tax".to_string(), 80),
            ("close_profit_tax".to_string(), 85),
            ("close_79".to_string(), 90),
            ("final_checks".to_string(), 99),
        ]
    );
    // The module and the declared accounts are published through RPC (CONS-1 reads them there).
    assert_eq!(steps[5]["module"], "fop");
    assert_eq!(steps[5]["postsTo"], json!(["949", "641"]));
    assert_eq!(steps[3]["module"], "engine");
    // Writing off class 8 is a core step.
    assert_eq!(steps[2]["module"], "engine");
    assert_eq!(steps[1]["module"], "engine");
    assert_eq!(steps[1]["postsTo"], json!([]));
    assert_eq!(steps[7]["module"], "closing");
    let infos = t.app.closing_step_infos();
    assert_eq!(serde_json::to_value(&infos).unwrap(), steps);
    assert_eq!(infos[5].module, "fop");
    assert_eq!(
        infos[5].posts_to,
        vec!["949".to_string(), "641".to_string()]
    );
    let errors = order_violations(
        infos
            .iter()
            .map(|i| (i.code.as_str(), i.order, i.posts_to.as_slice())),
    );
    assert!(errors.is_empty(), "{errors:?}");
}

// ---------------------------------------------------------------------------------------------
// Table parts of catalogs (`person`), parameter series

#[test]
fn catalog_table_parts_are_validated_row_by_row() {
    let mut t = TestApp::builder()
        .configure(|m| {
            m.catalog(
                CatalogTypeMeta::new("test_person", "Особа", "Особи").table(TableMeta::new(
                    "children",
                    "Діти",
                    vec![
                        FieldMeta::string("name", "ПІБ").required(),
                        FieldMeta::date("birthDate", "Дата народження").required(),
                        FieldMeta::string("rnokpp", "РНОКПП").check(FieldCheck::Rnokpp),
                        FieldMeta::reference("unit", "Одиниця", "unit"),
                        FieldMeta::amount("allowance", "Сума"),
                    ],
                )),
            );
        })
        .build();
    let unit = t.unit("pcs");
    let e = t.err(
        "catalog.save",
        json!({"type": "test_person", "item": {"name": "Петренко Олена", "data": {"children": [
            {"name": "Іван", "birthDate": "2020-05-01"},
            {"name": "", "birthDate": "01.05.2020"}
        ]}}}),
    );
    assert_eq!(e.code, 1001);
    let msgs: Vec<(String, String)> = e.data["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| {
            (
                m["field"].as_str().unwrap().to_string(),
                m["message"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    assert_eq!(
        msgs,
        vec![
            (
                "data.children[1].name".to_string(),
                "Діти, рядок 2: не заповнено поле «ПІБ»".to_string()
            ),
            (
                "data.children[1].birthDate".to_string(),
                "Діти, рядок 2: поле «Дата народження»: некоректна дата (очікується РРРР-ММ-ДД)"
                    .to_string()
            ),
        ]
    );
    let e = t.err(
        "catalog.save",
        json!({"type": "test_person", "item": {"name": "Х", "data": {"children": {"name": "Іван"}}}}),
    );
    assert_eq!(e.data["messages"][0]["field"], "data.children");
    let ok = t.ok(
        "catalog.save",
        json!({"type": "test_person", "item": {"name": "Петренко Олена", "data": {"children": [
            {"name": "Іван", "birthDate": "2020-05-01", "rnokpp": "3111111111", "unit": unit, "allowance": "12,5"}
        ]}}}),
    );
    let row = &ok["data"]["children"][0];
    assert_eq!(row["allowance"], "12.50", "numbers are normalized");
    assert!(row["unit$"].is_string(), "display names in rows");
    assert_eq!(ok["warnings"][0]["field"], "data.children[0].rnokpp");
    assert!(
        ok["warnings"][0]["message"]
            .as_str()
            .unwrap()
            .starts_with("Діти, рядок 1: "),
        "{}",
        ok["warnings"][0]["message"]
    );
    let meta = t.ok("meta.catalogTypes", json!({}));
    let person = meta
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["code"] == "test_person")
        .unwrap();
    assert_eq!(person["tables"][0]["name"], "children");
}

#[test]
fn parameter_definitions_and_monthly_series_through_rpc() {
    let mut t = crate::data_model::with_series();
    let defs = t.ok("norms.list", json!({}));
    let cpi = defs
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["code"] == crate::data_model::SERIES_CODE)
        .expect("the series is described");
    assert_eq!(cpi["kind"], "MONTHLY_SERIES");
    let r = t.ok(
        "norms.series.import",
        json!({"code": crate::data_model::SERIES_CODE, "csv": "місяць;значення\n2026-10;100,5\n11.2026;101.2\n",
               "legalRef": "Держстат (вигаданий приклад для тесту)"}),
    );
    // The months after the built-in series (it ends with September 2026).
    assert_eq!(r["added"], json!(["2026-10", "2026-11"]));
    let s = t.ok(
        "norms.series.get",
        json!({"code": crate::data_model::SERIES_CODE, "from": "2026-10", "to": "2026-11"}),
    );
    let values: Vec<&str> = s
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["value"].as_str().unwrap())
        .collect();
    assert_eq!(values.len(), 2);
    assert!(values[0].starts_with("100.5"), "{values:?}");
    assert_eq!(
        t.err(
            "norms.series.get",
            json!({"code": crate::data_model::SERIES_CODE, "from": "2026-10", "to": "2026-09"})
        )
        .code,
        1001
    );
    let bad = t.err(
        "norms.series.import",
        json!({"code": crate::data_model::SERIES_CODE, "csv": "2026-11;abc"}),
    );
    assert_eq!(bad.code, 1001);
}
