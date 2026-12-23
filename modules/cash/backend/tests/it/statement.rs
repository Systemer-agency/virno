//! `cash.bankStatement.preview` / `cash.bankStatement.import` on fixture files (1CClientBankExchange,
//! Windows-1251 and UTF-8).

use crate::common::*;
use base64::Engine as _;
use engine::prelude::*;
use pretty_assertions::assert_eq;

const MARCH_CP1251: &[u8] = include_bytes!("../fixtures/statement_march_cp1251.txt");
const MARCH_UTF8: &[u8] = include_bytes!("../fixtures/statement_march_utf8.txt");
const SEA_UTF8: &[u8] = include_bytes!("../fixtures/statement_sea_utf8.txt");

fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

struct Sx {
    f: Fx,
    customer2: Id,
    sale2: Id,
    invoice: Id,
}

fn setup() -> Sx {
    let mut f = Fx::new();
    f.open_money("20000.00", "0");
    let customer2 = f.t.catalog(
        "counterparty",
        "ТОВ «Бета»",
        json!({"kind": "LEGAL", "iban": CUSTOMER2_IBAN}),
    );
    let sale2 = f.t.catalog(
        "contract",
        "Договір з Бетою",
        json!({"org": f.org, "counterparty": customer2, "kind": "SALE"}),
    );
    let mut inv = f.t.doc_json(
        "trade.customer_invoice",
        f.org,
        "2026-03-02",
        json!({"counterparty": f.customer, "contract": f.sale, "amount": "1200"}),
        json!({}),
    );
    inv["number"] = json!("РП-000003");
    let inv = f.t.save_doc(inv, false);
    Sx {
        invoice: id(&inv["id"]),
        f,
        customer2,
        sale2,
    }
}

fn params(sx: &Sx, bank: Id, content: &[u8]) -> Value {
    json!({"org": sx.f.org, "bankAccount": bank, "content": b64(content), "format": "1c"})
}

fn line<'a>(r: &'a Value, number: &str) -> &'a Value {
    r["lines"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["number"] == number)
        .unwrap_or_else(|| panic!("line {number} not found"))
}

#[test]
fn parse_recognizes_every_line() {
    let mut sx = setup();
    let p = params(&sx, sx.f.bank, MARCH_CP1251);
    let r = sx.f.t.ok("cash.bankStatement.preview", p);
    let s = &r["summary"];
    assert_eq!(s["encoding"], "windows-1251");
    assert_eq!(s["openingBalance"], "20000.00");
    assert_eq!(s["closingBalance"], "6950.00");
    // in: 1200 + 600 + 300 = 2100.00; out: 2400 + 1500 + 150 + 2000 + 5000 + 4100 = 15150.00
    assert_eq!(s["totalIn"], "2100.00");
    assert_eq!(s["totalOut"], "15150.00");
    assert_eq!(s["documents"], 9);
    assert_eq!(s["new"], 9);
    assert_eq!(s["recognized"], 8);
    let codes: Vec<&str> = r["checks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["code"].as_str().unwrap())
        .collect();
    assert_eq!(
        codes,
        vec![
            "cash.statement_balance_ok",
            "cash.statement_opening_matches_ledger"
        ]
    );

    // 1: customer by ЄДРПОУ + invoice number from the purpose
    let l = line(&r, "101");
    assert_eq!(l["direction"], "IN");
    assert_eq!(l["date"], "2026-03-05");
    assert_eq!(l["counterparty"], json!(sx.f.customer));
    assert_eq!(l["contract"], json!(sx.f.sale));
    assert_eq!(l["invoice"], json!(sx.invoice));
    assert_eq!(l["match"]["kind"], "counterparty");
    assert_eq!(l["match"]["docType"], "cash.bank_receipt");
    assert_eq!(l["match"]["operation"], "CUSTOMER_PAYMENT");
    assert_eq!(l["match"]["confidence"], 95);
    assert_eq!(l["match"]["confidenceLabel"], "висока");
    assert!(l["match"]["reason"].as_str().unwrap().contains("РП-000003"));
    // 2: by IBAN only, the only sale contract
    let l = line(&r, "102");
    assert_eq!(l["counterparty"], json!(sx.customer2));
    assert_eq!(l["contract"], json!(sx.sale2));
    assert_eq!(l["match"]["confidence"], 90);
    // 3: supplier
    let l = line(&r, "501");
    assert_eq!(l["match"]["operation"], "SUPPLIER_PAYMENT");
    assert_eq!(l["contract"], json!(sx.f.purchase));
    // 4: tax by the budget code
    let l = line(&r, "502");
    assert_eq!(l["match"]["kind"], "tax");
    assert_eq!(l["match"]["operation"], "TAX_PAYMENT");
    assert_eq!(l["tax"], json!(sx.f.id_of("tax", "vat")));
    assert_eq!(l["match"]["confidence"], 95);
    // 5: bank fee
    let l = line(&r, "503");
    assert_eq!(l["match"]["kind"], "bankFee");
    assert_eq!(l["match"]["operation"], "BANK_FEE");
    // 6: own СЕА account
    let l = line(&r, "504");
    assert_eq!(l["match"]["kind"], "vatTopup");
    assert_eq!(l["match"]["operation"], "VAT_ACCOUNT_TOPUP");
    // 7: unknown
    let l = line(&r, "103");
    assert_eq!(l["match"]["kind"], "unknown");
    assert_eq!(l["match"]["confidence"], 0);
    assert_eq!(l["match"]["confidenceLabel"], "не розпізнано");
    assert!(l["match"]["reason"].as_str().unwrap().contains("43000001"));
    // 8: salary to the employee found by РНОКПП
    let l = line(&r, "505");
    assert_eq!(l["match"]["kind"], "salary");
    assert_eq!(l["employee"], json!(sx.f.employee));
    assert_eq!(l["match"]["confidence"], 85);
    // 9: currency purchase
    let l = line(&r, "506");
    assert_eq!(l["match"]["docType"], "cash.currency_purchase");
    // parsing writes nothing
    let list = sx.f.t.ok(
        "doc.list",
        json!({"types": ["cash.bank_receipt", "cash.bank_payment"]}),
    );
    assert_eq!(list["total"], 0);
}

#[test]
fn windows_1251_and_utf8_give_the_same_result() {
    let mut sx = setup();
    let a1 = sx.f.t.ok(
        "cash.bankStatement.preview",
        params(&sx, sx.f.bank, MARCH_CP1251),
    );
    let a2 = sx.f.t.ok(
        "cash.bankStatement.preview",
        params(&sx, sx.f.bank, MARCH_UTF8),
    );
    assert_eq!(a1["lines"], a2["lines"]);
    assert_eq!(a2["summary"]["encoding"], "UTF-8");
    assert_eq!(line(&a1, "101")["counterpartyName"], "ТОВ «Альфа»");
}

#[test]
fn import_creates_drafts_and_skips_duplicates() {
    let mut sx = setup();
    let mut p = params(&sx, sx.f.bank, MARCH_UTF8);
    p["createDrafts"] = json!(true);
    let r = sx.f.t.ok("cash.bankStatement.import", p.clone());
    assert_eq!(r["created"].as_array().unwrap().len(), 9);
    assert_eq!(r["posted"], json!([]));
    assert_eq!(r["errors"], json!([]));
    // documents by type
    let count = |t: &mut engine::testing::TestApp, ty: &str| {
        t.ok("doc.list", json!({"types": [ty], "status": "DRAFT"}))["total"].clone()
    };
    assert_eq!(count(&mut sx.f.t, "cash.bank_receipt"), 3);
    assert_eq!(count(&mut sx.f.t, "cash.bank_payment"), 5);
    assert_eq!(count(&mut sx.f.t, "cash.currency_purchase"), 1);
    // The customer payment draft carries everything recognized.
    let rec = sx.f.t.ok(
        "doc.list",
        json!({"types": ["cash.bank_receipt"], "counterparty": sx.f.customer}),
    );
    let doc = sx.f.t.ok("doc.get", json!({"id": rec["items"][0]["id"]}));
    assert_eq!(doc["date"], "2026-03-05");
    assert_eq!(doc["header"]["operation"], "CUSTOMER_PAYMENT");
    assert_eq!(doc["header"]["amount"], "1200.00");
    assert_eq!(doc["header"]["invoice"], json!(sx.invoice));
    assert_eq!(doc["header"]["vatRate"], "20");
    assert_eq!(doc["header"]["vatAmount"], "200.00");
    assert_eq!(doc["header"]["extNumber"], "101");
    assert_eq!(doc["header"]["counterpartyIban"], CUSTOMER_IBAN);
    assert!(
        doc["header"]["importKey"]
            .as_str()
            .unwrap()
            .contains("|IN|2026-03-05|101|")
    );
    assert!(
        doc["comment"]
            .as_str()
            .unwrap()
            .starts_with("Імпорт виписки:")
    );
    // The second recognition and import find every line already imported.
    let mut again = p.clone();
    if let Some(o) = again.as_object_mut() {
        o.remove("createDrafts");
    }
    let a2 = sx.f.t.ok("cash.bankStatement.preview", again);
    assert_eq!(a2["summary"]["duplicates"], 9);
    assert_eq!(line(&a2, "101")["status"], "duplicate");
    let r2 = sx.f.t.ok("cash.bankStatement.import", p);
    assert_eq!(r2["created"], json!([]));
    assert_eq!(r2["skipped"].as_array().unwrap().len(), 9);
    assert!(
        r2["skipped"][0]["reason"]
            .as_str()
            .unwrap()
            .starts_with("Уже відображено")
    );
    assert_eq!(
        sx.f.t
            .ok("doc.list", json!({"types": ["cash.bank_receipt"]}))["total"],
        3
    );
}

#[test]
fn import_with_posting_reports_lines_that_need_attention() {
    let mut sx = setup();
    let mut p = params(&sx, sx.f.bank, MARCH_CP1251);
    p["post"] = json!(true);
    let r = sx.f.t.ok("cash.bankStatement.import", p);
    assert_eq!(r["created"].as_array().unwrap().len(), 9);
    // posted: 101, 102, 501, 502, 503, 504, 505; not posted: 103 (no account), 506 (no USD account)
    assert_eq!(r["posted"].as_array().unwrap().len(), 7);
    let errs = r["errors"].as_array().unwrap();
    assert_eq!(errs.len(), 2);
    let idx: Vec<i64> = errs.iter().map(|e| e["index"].as_i64().unwrap()).collect();
    assert_eq!(idx, vec![7, 9]);
    assert!(
        errs[0]["message"]
            .as_str()
            .unwrap()
            .contains("не проведено")
    );
    // 20000.00 + 1200.00 + 600.00 − 2400.00 − 1500.00 − 150.00 − 2000.00 − 5000.00 = 10750.00
    assert_eq!(
        sx.f.cash_balance("BANK", sx.f.bank, "2026-03-31"),
        a("10750.00")
    );
    assert_eq!(
        sx.f.cash_balance("BANK", sx.f.sea, "2026-03-31"),
        a("2000.00")
    );
    // The customer prepaid (no shipment yet): Кт 681.
    assert_eq!(sx.f.t.net(sx.f.org, "681", "2026-03-31"), a("-1800.00"));
    // The tax paid Дт 641 1500.00 less the VAT of the advances received (Дт 643 Кт 641): (1200.00 +
    // 600.00) × 20 / 120 = 300.00 → 1500.00 − 300.00 = 1200.00.
    assert_eq!(sx.f.t.net(sx.f.org, "641", "2026-03-31"), a("1200.00"));
    // Closing step sees the two drafts.
    let out = sx.f.t.write(|ctx| {
        let steps = ctx.app().closing_steps().to_vec();
        let step = steps.iter().find(|s| s.code() == "cash.control").unwrap();
        engine::testing::run_closing_step(ctx, step.as_ref(), &sx.f.org, "2026-03".parse().unwrap())
    });
    let drafts: Vec<&Diagnostic> = out
        .diagnostics
        .iter()
        .filter(|d| d.code() == "cash.cash_doc_not_posted")
        .collect();
    assert_eq!(drafts.len(), 2);
    assert!(
        drafts[0]
            .cause
            .as_deref()
            .unwrap()
            .contains("імпортом виписки")
    );
}

#[test]
fn unknown_counterparties_can_be_created() {
    let mut sx = setup();
    let mut p = params(&sx, sx.f.bank, MARCH_UTF8);
    p["createCounterparties"] = json!(true);
    let r = sx.f.t.ok("cash.bankStatement.import", p);
    // The import answers the counterparty it created; the line is recognized by it afterwards.
    let made = r["counterparties"].as_array().unwrap();
    assert_eq!(made.len(), 1);
    let after = sx.f.t.ok(
        "cash.bankStatement.preview",
        params(&sx, sx.f.bank, MARCH_UTF8),
    );
    let l = line(&after, "103");
    assert_eq!(l["match"]["kind"], "counterparty");
    assert_eq!(l["counterparty"], made[0]);
    let list = sx.f.t.ok(
        "catalog.list",
        json!({"type": "counterparty", "search": "Невідомий"}),
    );
    assert_eq!(list["total"], 1);
    assert_eq!(list["items"][0]["data"]["edrpou"], "43000001");
    assert_eq!(list["items"][0]["data"]["iban"], UNKNOWN_IBAN);
}

/// When the import cannot create a new counterparty, it does not drop it silently: the line is
/// imported without one (to be chosen by hand), and the reason is added to the import's list of
/// errors. A code that is neither ЄДРПОУ (8 digits) nor РНОКПП (10 digits) creates no card.
#[test]
fn a_counterparty_the_import_cannot_create_is_reported() {
    let mut sx = setup();
    let file = String::from_utf8(MARCH_UTF8.to_vec())
        .unwrap()
        .replace("ПлательщикОКПО=43000001", "ПлательщикОКПО=4300001");
    let mut p = params(&sx, sx.f.bank, file.as_bytes());
    p["createCounterparties"] = json!(true);
    let r = sx.f.t.ok("cash.bankStatement.import", p);
    assert_eq!(r["counterparties"], json!([]));
    let errs = r["errors"].as_array().unwrap();
    assert!(
        errs.iter().any(|e| e["message"]
            == "Контрагента не створено: у рядку немає коду ЄДРПОУ (8 цифр) чи РНОКПП (10 цифр), \
                а є «4300001» — оберіть контрагента вручну"),
        "{errs:?}"
    );
    let list = sx.f.t.ok(
        "catalog.list",
        json!({"type": "counterparty", "search": "Невідомий"}),
    );
    assert_eq!(list["total"], 0);
}

#[test]
fn own_transfer_is_recorded_once_from_either_statement() {
    // The current account statement first, then the СЕА statement.
    let mut sx = setup();
    sx.f.t.ok(
        "cash.bankStatement.import",
        params(&sx, sx.f.bank, MARCH_UTF8),
    );
    let a = sx.f.t.ok(
        "cash.bankStatement.preview",
        params(&sx, sx.f.sea, SEA_UTF8),
    );
    let l = line(&a, "504");
    assert_eq!(l["status"], "duplicate");
    assert_eq!(l["match"]["kind"], "vatTopup");
    let r =
        sx.f.t
            .ok("cash.bankStatement.import", params(&sx, sx.f.sea, SEA_UTF8));
    assert_eq!(r["created"], json!([]));

    // The СЕА statement first: the payment is recorded on the current account.
    let mut sx = setup();
    let r =
        sx.f.t
            .ok("cash.bankStatement.import", params(&sx, sx.f.sea, SEA_UTF8));
    let created = r["created"].as_array().unwrap();
    assert_eq!(created.len(), 1);
    let doc = sx.f.t.ok("doc.get", json!({"id": created[0]}));
    assert_eq!(doc["type"], "cash.bank_payment");
    assert_eq!(doc["header"]["bankAccount"], json!(sx.f.bank));
    assert_eq!(doc["header"]["targetBankAccount"], json!(sx.f.sea));
    assert_eq!(doc["header"]["operation"], "VAT_ACCOUNT_TOPUP");
    let a = sx.f.t.ok(
        "cash.bankStatement.preview",
        params(&sx, sx.f.bank, MARCH_UTF8),
    );
    assert_eq!(line(&a, "504")["status"], "duplicate");
    let r = sx.f.t.ok(
        "cash.bankStatement.import",
        params(&sx, sx.f.bank, MARCH_UTF8),
    );
    assert_eq!(r["created"].as_array().unwrap().len(), 8);
}

#[test]
fn ledger_difference_is_reported() {
    let mut sx = setup();
    // An extra receipt before the statement period changes the ledger opening balance.
    sx.f.post(
        "cash.bank_receipt",
        "2026-02-28",
        json!({"operation": "OTHER", "corrAccount": "719", "amount": "5"}),
    );
    let r = sx.f.t.ok(
        "cash.bankStatement.preview",
        params(&sx, sx.f.bank, MARCH_UTF8),
    );
    let c = r["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["code"] == "cash.statement_opening_differs_from_ledger")
        .expect("difference check");
    // Ledger 20 005,00, statement 20 000,00 → difference −5,00 (Ukrainian number format).
    assert!(c["message"].as_str().unwrap().contains("20 005,00"), "{c}");
    assert!(c["message"].as_str().unwrap().contains("-5,00"), "{c}");
}

#[test]
fn invalid_input_is_explained() {
    let mut sx = setup();
    // The statement is for the current account, not for СЕА.
    let err = sx.f.t.err(
        "cash.bankStatement.preview",
        params(&sx, sx.f.sea, MARCH_UTF8),
    );
    assert_eq!(err.code, 1001);
    assert_eq!(err.data["messages"][0]["field"], "bankAccount");
    assert!(
        err.message.contains("Виписку сформовано для рахунку"),
        "{}",
        err.message
    );
    // not base64
    let mut p = params(&sx, sx.f.bank, MARCH_UTF8);
    p["content"] = json!("@@@");
    let err = sx.f.t.err("cash.bankStatement.preview", p);
    assert_eq!(err.data["messages"][0]["field"], "content");
    // not a statement
    let err = sx.f.t.err(
        "cash.bankStatement.preview",
        params(&sx, sx.f.bank, "Дата;Сума\n01.03.2026;100".as_bytes()),
    );
    assert!(
        err.message.contains("1CClientBankExchange"),
        "{}",
        err.message
    );
    // unsupported format
    let mut p = params(&sx, sx.f.bank, MARCH_UTF8);
    p["format"] = json!("mt940");
    let err = sx.f.t.err("cash.bankStatement.preview", p);
    assert_eq!(err.data["messages"][0]["field"], "format");
    // A bank account of another organization.
    let other = sx.f.t.org("ТОВ «Інша»");
    let mut p = params(&sx, sx.f.bank, MARCH_UTF8);
    p["org"] = json!(other);
    let err = sx.f.t.err("cash.bankStatement.preview", p);
    assert!(
        err.message.contains("належить іншій організації"),
        "{}",
        err.message
    );
    // missing params
    let err =
        sx.f.t
            .err("cash.bankStatement.preview", json!({"org": sx.f.org}));
    assert_eq!(err.code, 1001);
    let fields: Vec<&str> = err.data["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["field"].as_str().unwrap())
        .collect();
    assert_eq!(fields, vec!["bankAccount", "content"]);
}

#[test]
fn foreign_lines_and_duplicates_inside_the_file_are_skipped() {
    let mut sx = setup();
    let text = format!(
        "1CClientBankExchange\nКодировка=UTF-8\n\
         СекцияДокумент=Платежное поручение\nНомер=1\nДата=02.03.2026\nСумма=10.00\n\
         ПлательщикСчет={CUSTOMER_IBAN}\nПлательщикОКПО=41000001\nПолучательСчет={ORG_IBAN}\n\
         НазначениеПлатежа=Оплата\nКонецДокумента\n\
         СекцияДокумент=Платежное поручение\nНомер=1\nДата=02.03.2026\nСумма=10.00\n\
         ПлательщикСчет={CUSTOMER_IBAN}\nПлательщикОКПО=41000001\nПолучательСчет={ORG_IBAN}\n\
         НазначениеПлатежа=Оплата\nКонецДокумента\n\
         СекцияДокумент=Платежное поручение\nНомер=2\nДата=02.03.2026\nСумма=10.00\n\
         ПлательщикСчет={CUSTOMER_IBAN}\nПолучательСчет={SUPPLIER_IBAN}\n\
         НазначениеПлатежа=Чужий платіж\nКонецДокумента\nКонецФайла\n"
    );
    let r = sx.f.t.ok(
        "cash.bankStatement.import",
        params(&sx, sx.f.bank, text.as_bytes()),
    );
    assert_eq!(r["created"].as_array().unwrap().len(), 1);
    let skipped = r["skipped"].as_array().unwrap();
    assert_eq!(skipped.len(), 2);
    assert!(
        skipped[0]["reason"]
            .as_str()
            .unwrap()
            .contains("повторюється")
    );
    assert!(
        skipped[1]["reason"]
            .as_str()
            .unwrap()
            .contains("не стосується рахунку")
    );
}

#[test]
fn a_copy_of_an_imported_document_releases_the_import_key() {
    let mut sx = setup();
    let r = sx.f.t.ok(
        "cash.bankStatement.import",
        params(&sx, sx.f.bank, MARCH_UTF8),
    );
    let first = r["created"][0].clone();
    let copy = sx.f.t.ok("doc.copy", json!({"id": first}));
    assert!(copy["header"].get("importKey").is_none());
    // The bank payment order number belongs to the statement line as well.
    assert!(copy["header"].get("extNumber").is_none());
    let saved = sx.f.t.save_doc(copy, false);
    assert!(saved["header"].get("importKey").is_none());
    // The original keeps its key, so the line is still recognized as imported.
    let original = sx.f.t.ok("doc.get", json!({"id": first}));
    assert!(original["header"]["importKey"].is_string());
    let again = sx.f.t.ok(
        "cash.bankStatement.preview",
        params(&sx, sx.f.bank, MARCH_UTF8),
    );
    assert_eq!(line(&again, "101")["duplicateOf"], first);
}

/// A broken stored payment must stop the recognition: read as zero, it would show a paid invoice as
/// unpaid and offer it for another payment. The paid amount is the receipt's amount in the invoice
/// currency, not its hryvnia `amountUah`.
#[test]
fn recognition_reports_a_broken_stored_payment() {
    let mut sx = setup();
    let mut p = params(&sx, sx.f.bank, MARCH_UTF8);
    p["createDrafts"] = json!(true);
    sx.f.t.ok("cash.bankStatement.import", p);
    let rec = sx.f.t.ok(
        "doc.list",
        json!({"types": ["cash.bank_receipt"], "counterparty": sx.f.customer}),
    );
    let receipt = rec["items"][0]["id"].as_str().unwrap().to_string();
    let changed = engine::testing::unguarded(|| {
        sx.f.t.conn.execute(
            "UPDATE pri_core_documents SET status = 'POSTED',
                    body = json_set(body, '$.header.amount', 'зламано') WHERE id = ?1",
            [&receipt],
        )
    })
    .unwrap();
    assert_eq!(changed, 1);
    let err = sx.f.t.err(
        "cash.bankStatement.preview",
        params(&sx, sx.f.bank, MARCH_UTF8),
    );
    assert!(err.message.contains("«зламано»"), "{}", err.message);
}
