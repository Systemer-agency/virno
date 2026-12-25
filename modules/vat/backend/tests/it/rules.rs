//! The accounting rules of the `vat.invoices` register: a VAT entry on 641 of a tax document that
//! its register movements do not show is a program defect. The public API cannot produce it, so the
//! tests write it through the write API on a posted document, and the rule must stop the commit
//! with 1008. The legal operations are an accounting scenario.

use crate::common::World;
use engine::prelude::*;

/// An entry `Дт dr Кт cr` of 1.00 written on a posted document `doc` behind its posting: the
/// commit is rolled back with 1008 by the rule `code`.
fn stray_entry_is_rolled_back(w: &mut World, doc: Id, entry: GlEntry, code: &str) {
    let d = w.t.doc(doc);
    let rec = engine::testing::recorder(engine::typed::AnyDocRef(doc), d.org, d.moment());
    let err =
        w.t.try_write(|ctx| {
            let chart = ctx.chart()?;
            engine::testing::raw(ctx).insert_gl_entry(&rec, "primary", &entry.line(99), &chart)?;
            Ok(())
        })
        .unwrap_err();
    assert_eq!(err.code(), 1008, "{err}");
    let Error::Integrity { violations } = err else {
        panic!("not an integrity error");
    };
    assert!(violations.iter().any(|v| v.code == code), "{violations:#?}");
}

/// A tax invoice keyed in by hand books nothing (the document of the event books the liability), so
/// the rule does not check it. The tax invoice that books its own liability is type 14 (services of
/// a nonresident, п. 208.2 ПКУ): Дт 644 Кт 641.
#[test]
fn a_tax_invoice_with_an_entry_off_its_register_is_rolled_back() {
    let mut w = World::on("2026-03-31");
    let vendor = w.t.catalog(
        "counterparty",
        "Example Software Ltd",
        json!({"kind": "NONRESIDENT", "vatPayer": false}),
    );
    // ПН типу 14: 1 × 1 000,00, ПДВ 1 000,00 × 20 % = 200,00 (Дт 644 Кт 641)
    let doc = w.t.doc_json(
        "vat.tax_invoice",
        w.org,
        "2026-03-10",
        json!({"counterparty": vendor, "reasonType": "14", "firstEvent": "SHIPMENT"}),
        json!({"goods": [{"item": w.service, "qty": "1", "price": "1000"}]}),
    );
    let ti = w.t.save_doc(doc, true);
    let id = Id::parse(ti["id"].as_str().unwrap()).unwrap();
    assert_eq!(
        crate::common::triples(&w.t, id),
        vec![("644".into(), "641".into(), Amount::from_int(200))]
    );
    let vat = w.t.by_code("tax", "vat").to_string();
    // One more hryvnia of liabilities that no tax invoice shows: 201,00 in the ledger, 200,00 in
    // the register.
    let entry = GlEntry::new("644", "641", Amount::from_int(1))
        .dr_subs([vendor.to_string()])
        .cr_subs([vat]);
    stray_entry_is_rolled_back(&mut w, id, entry, "vat.output_ledger_matches_invoices");
    // The document stays as posted: 200,00 on Кт 641.
    assert_eq!(w.net("641", "2026-03-31"), -Amount::from_int(200));
}

#[test]
fn an_incoming_tax_invoice_with_an_entry_off_its_register_is_rolled_back() {
    let mut w = World::on("2026-03-31");
    // Receipt 10 × 120,00 = 1 200,00, ПДВ 200,00 (Дт 644).
    w.buy("2026-03-03", &[(w.sugar, "10", "120")]);
    let doc = w.t.doc_json(
        "vat.incoming_tax_invoice",
        w.org,
        "2026-03-10",
        json!({"counterparty": w.supplier, "contract": w.purchase,
               "supplierNumber": "15", "supplierDate": "2026-03-03",
               "registrationDate": "2026-03-10"}),
        json!({"goods": [{"item": w.sugar, "qty": "10", "price": "100"}]}),
    );
    let saved = w.t.save_doc(doc, true);
    let id = Id::parse(saved["id"].as_str().unwrap()).unwrap();
    assert_eq!(w.net("644", "2026-03-31"), Amount::ZERO);
    let vat = w.t.ok("catalog.list", json!({"type": "tax", "limit": 100}))["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["code"] == "vat")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    // One more hryvnia of tax credit than the registered tax invoice.
    let entry = GlEntry::new("641", "644", Amount::from_int(1))
        .dr_subs([vat])
        .cr_subs([w.supplier.to_string(), w.purchase.to_string()]);
    stray_entry_is_rolled_back(&mut w, id, entry, "vat.input_ledger_matches_invoices");
    assert_eq!(w.net("641", "2026-03-31"), Amount::from_int(200));
}

/// `vat.no_credit_from_non_payer` (Т12): the application's documents force «Без ПДВ» for a supplier
/// who is not a VAT payer, so to produce the violation the test uses a stub, checked by the rules,
/// that writes a purchase first event with VAT for such a supplier (a module defect): the commit is
/// rolled back with 1008 (`Cm·Bug`). The status is the one on the document date: the same stub is
/// legal for a supplier registered as a VAT payer before that date.
#[test]
fn a_purchase_from_a_non_payer_with_vat_is_rolled_back() {
    use engine::testing::FnDocument;
    let t = crate::common::app_with("2026-03-31", |app| {
        app.document(
            FnDocument::new(
                DocumentTypeMeta::new("test_bad_purchase", "Закупівля (тест)", "Закупівлі", "test")
                    .moves(&["vat_events"])
                    // The supplier is the deal party, as every purchase of a module declares it
                    // (the rule finds it by the role).
                    .field(
                        FieldMeta::reference("counterparty", "Контрагент", "counterparty")
                            .party(engine::meta::PartyMeta::default().settles())
                            .required(),
                    )
                    .field(FieldMeta::reference("contract", "Договір", "contract")),
                |_ctx, doc| {
                    let cp = doc.header.req_id("counterparty", "Контрагент")?;
                    let contract = doc.header.get_id("contract")?;
                    let mut set = MovementSet::new();
                    // 100,00 + 20 % = 120,00 with VAT 20,00 although the supplier pays no VAT
                    set.movement(
                        RegMovement::receipt("vat_events")
                            .dim("counterparty", cp)
                            .dim_opt("contract", contract)
                            .dim("direction", "IN")
                            .dim("event", "SHIPMENT")
                            .amount("amountWithVat", Amount::from_int(120))
                            .amount("vatAmount", Amount::from_int(20))
                            .int("rateBp", 2000)
                            .attrs(json!({"vatRate": "20"})),
                    );
                    Ok(set)
                },
            )
            .checked(),
        );
    });
    let mut w = World::with_app(t);
    let fop = w.t.catalog(
        "counterparty",
        "ТОВ «Неплатник»",
        json!({"kind": "LEGAL", "edrpou": "30000011", "vatPayer": false}),
    );
    let doc = w.t.doc_json(
        "test_bad_purchase",
        w.org,
        "2026-03-10",
        json!({"counterparty": fop}),
        json!({}),
    );
    let err = w.t.err("doc.save", json!({"doc": doc, "post": true}));
    assert_eq!(err.code, 1008, "{err:?}");
    assert!(
        err.data
            .to_string()
            .contains("vat.no_credit_from_non_payer"),
        "{err:?}"
    );
    assert!(
        err.data
            .to_string()
            .contains("неплатника ПДВ має ПДВ 20,00"),
        "{err:?}"
    );
    // Registered as a VAT payer from 15.03.2026: a purchase on 20.03 with VAT is legal, one on
    // 14.03 is not (п. 183.9 ПКУ (unverified)).
    let payer = w.t.catalog(
        "counterparty",
        "ТОВ «Новий платник»",
        json!({"kind": "LEGAL", "edrpou": "30000012", "ipn": "300000120001", "vatPayer": true,
               "vatPayerFrom": "2026-03-15"}),
    );
    w.t.post_doc(
        "test_bad_purchase",
        w.org,
        "2026-03-20",
        json!({"counterparty": payer}),
        json!({}),
    );
    let early = w.t.doc_json(
        "test_bad_purchase",
        w.org,
        "2026-03-14",
        json!({"counterparty": payer}),
        json!({}),
    );
    let err = w.t.err("doc.save", json!({"doc": early, "post": true}));
    assert_eq!(err.code, 1008, "{err:?}");
    let found = w.t.ok("integrity.start", json!({}));
    assert!(
        !found.to_string().contains("vat.no_credit_from_non_payer"),
        "{found:#}"
    );
}
