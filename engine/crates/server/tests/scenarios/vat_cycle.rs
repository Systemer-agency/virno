//! Cash + trade + VAT: a bank prepayment, the shipment against it, the first event, the tax invoice
//! drafted «на підставі» and by `vat.taxInvoice.generate`, ЄРПН registration, the incoming tax
//! invoice of the purchase, the declaration and the payment of the tax from СЕА.

use engine::prelude::*;
use pretty_assertions::assert_eq;

use crate::common::*;

fn sorted(mut v: Vec<(String, String, Amount)>) -> Vec<(String, String, Amount)> {
    v.sort();
    v
}

#[test]
fn prepayment_sale_first_event_tax_invoices_erpn_and_declaration() {
    let mut w = World::new("2026-02-28");
    w.open("100000");
    let org = w.org;
    w.t.ok(
        "vat.dataTable.set",
        json!({"org": org, "codes": [{"kind": "UKTZED", "code": "1701"}]}),
    );

    // 01.02 purchase 10 × 60.00 = 600.00 incl. VAT 100.00
    let purchase = w.buy("2026-02-01", "10", "60");
    // On 03.02 the customer prepays 1 200.00. There is no debt yet, so all of it is an advance
    // (681). The VAT in the payment is 1 200 / 6 = 200.00. The advance is the first event and books
    // its own liability, Дт 643 Кт 641.
    let payment = w.receive_payment("2026-02-03", "1200");
    assert_eq!(
        sorted(w.entries_of(payment, "primary")),
        vec![tr("311", "681", "1200.00"), tr("643", "641", "200.00")]
    );
    assert_eq!(w.doc(payment)["header"]["vatAmount"], "200.00");
    // 04.02 top-up of the VAT account (СЕА) with 200.00 from the current account
    let topup = w.bank_doc(
        "cash.bank_payment",
        "2026-02-04",
        json!({"operation": "VAT_ACCOUNT_TOPUP", "targetBankAccount": w.sea, "amount": "200"}),
    );
    assert_eq!(
        w.entries_of(topup, "primary"),
        // The СЕА account is subaccount 315 (Інструкція № 291, рах. 31).
        vec![tr("315", "311", "200.00")]
    );
    // On 10.02 the shipment of 10 × 120.00 = 1 200.00 (VAT 200.00) offsets the advance: it closes
    // the VAT of the advance, 200 × 1 200 / 1 200 = 200.00 Дт 702 Кт 643, and nothing goes to 641.
    let sale = w.sell("2026-02-10", "10", "120");
    assert_eq!(
        sorted(w.entries_of(sale, "primary")),
        vec![
            tr("361", "702", "1200.00"),
            tr("681", "361", "1200.00"),
            tr("702", "643", "200.00"),
        ]
    );
    // FIFO cost of the whole first purchase: net 500.00
    assert_eq!(
        w.entries_of(sale, "inventory.costing"),
        vec![tr("902", "281", "500.00")]
    );

    // There is nothing to invoice «На підставі» the shipment: the prepayment already raised the
    // first event.
    let err = w.t.err(
        "doc.new",
        json!({"type": "vat.tax_invoice", "org": org, "basedOn": sale}),
    );
    assert_eq!(err.code, 1006);
    assert!(
        err.message.contains("не збільшує першу подію"),
        "{}",
        err.message
    );
    // «На підставі» the payment: the tax invoice for the prepayment.
    let draft = w.t.ok(
        "doc.new",
        json!({"type": "vat.tax_invoice", "org": org, "basedOn": payment}),
    );
    assert_eq!(draft["date"], "2026-02-03");
    assert_eq!(draft["basedOn"], json!(payment));
    assert_eq!(draft["header"]["firstEvent"], "PAYMENT");
    assert_eq!(draft["header"]["sourceDocument"], json!(payment));
    assert_eq!(draft["header"]["counterparty"], json!(w.customer));
    assert_eq!(draft["totals"]["total"], "1200.00");
    assert_eq!(draft["totals"]["vat"], "200.00");
    assert!(
        draft.get("extra").is_none(),
        "an unsaved draft has no ЄРПН state"
    );

    // The generator drafts (and posts) the same invoice for the period.
    let generated = w.t.ok(
        "vat.taxInvoice.generate",
        json!({"org": org, "period": "2026-02", "post": true}),
    );
    let created = generated["created"].as_array().unwrap();
    assert_eq!(created.len(), 1, "{generated:#}");
    let ti = &created[0];
    assert_eq!(ti["date"], "2026-02-03");
    assert_eq!(ti["status"], "POSTED");
    assert_eq!(ti["header"]["firstEvent"], "PAYMENT");
    assert_eq!(ti["totals"]["total"], "1200.00");
    assert_eq!(ti["totals"]["vat"], "200.00");
    let ti_id = id(&ti["id"]);
    // An invoice for a first event that the program already recorded books nothing: the liability
    // has been on 641 since the payment.
    assert_eq!(w.entries_of(ti_id, "primary"), vec![]);
    // A second attempt «на підставі» the payment is refused: the invoice exists.
    let err = w.t.err(
        "doc.new",
        json!({"type": "vat.tax_invoice", "org": org, "basedOn": payment}),
    );
    assert_eq!(err.code, 1006);
    assert!(err.message.contains("уже складено"), "{}", err.message);

    // The document carries its ЄРПН state; the ПН of 03.02 must be registered by 05.03.
    let got = w.doc(ti_id);
    assert_eq!(got["extra"]["erpn"]["status"], "NOT_SUBMITTED");
    assert_eq!(got["extra"]["erpn"]["deadline"], "2026-03-05");
    let r = w.t.ok(
        "vat.erpn.submit",
        json!({"id": ti_id, "date": "2026-02-05"}),
    );
    assert_eq!(r["status"], "REGISTERED", "{r:#}");
    assert_eq!(r["deadline"], "2026-03-05");
    assert_eq!(r["daysLate"], 0);
    assert_eq!(amt(&r["penalty"]), Amount::ZERO);
    let got = w.doc(ti_id);
    assert_eq!(got["extra"]["erpn"]["status"], "REGISTERED");
    // A registered invoice can be neither unposted nor deleted.
    let err = w.t.err("doc.unpost", json!({"id": ti_id}));
    assert_eq!(err.code, 1006);
    let err =
        w.t.err("doc.markDeleted", json!({"id": ti_id, "mark": true}));
    assert_eq!(err.code, 1006);
    let status = w.t.ok(
        "vat.erpnStatus.list",
        json!({"org": org, "period": "2026-02"}),
    );
    assert_eq!(status[0]["status"], "REGISTERED");

    // The incoming tax invoice of the purchase, «на підставі» the receipt.
    let mut incoming = w.t.ok(
        "doc.new",
        json!({"type": "vat.incoming_tax_invoice", "org": org, "basedOn": purchase}),
    );
    assert_eq!(incoming["header"]["counterparty"], json!(w.supplier));
    assert_eq!(incoming["header"]["contract"], json!(w.purchase));
    assert_eq!(incoming["header"]["supplierDate"], "2026-02-01");
    assert_eq!(incoming["totals"]["total"], "600.00");
    assert_eq!(incoming["totals"]["vat"], "100.00");
    incoming["date"] = json!("2026-02-20");
    incoming["header"]["supplierNumber"] = json!("15");
    incoming["header"]["registrationDate"] = json!("2026-02-20");
    let incoming = w.t.save_doc(incoming, true);
    let incoming_id = id(&incoming["id"]);
    assert_eq!(
        w.entries_of(incoming_id, "primary"),
        vec![tr("641", "644", "100.00")]
    );
    // СЕА: registered incoming 100.00 + top-ups 200.00 − registered outgoing 200.00 = 100.00
    let sea = w.t.ok(
        "vat.registrationLimit.get",
        json!({"org": org, "date": "2026-02-28"}),
    );
    assert_eq!(amt(&sea["balance"]), a("100.00"));
    assert_eq!(amt(&sea["components"]["incoming"]), a("100.00"));
    assert_eq!(amt(&sea["components"]["topups"]), a("200.00"));
    assert_eq!(amt(&sea["components"]["outgoing"]), a("200.00"));

    // February's declaration has liabilities of 200.00 (base 1 000.00), a credit of 100.00 (base
    // 500.00) and 200.00 − 100.00 = 100.00 payable.
    let d = w.t.ok(
        "vat.declaration.get",
        json!({"org": org, "period": "2026-02"}),
    );
    let line = |code: &str| {
        d["lines"]
            .as_array()
            .unwrap()
            .iter()
            .find(|l| l["code"] == code)
            .map(|l| (amt(&l["base"]), amt(&l["vat"])))
            .unwrap_or_else(|| panic!("line {code}"))
    };
    assert_eq!(line("1.1"), (a("1000.00"), a("200.00")));
    assert_eq!(line("10.1"), (a("500.00"), a("100.00")));
    assert_eq!(amt(&d["liabilities"]), a("200.00"));
    assert_eq!(amt(&d["credit"]), a("100.00"));
    assert_eq!(amt(&d["payable"]), a("100.00"));
    assert_eq!(amt(&d["refundable"]), Amount::ZERO);
    assert!(
        d["xml"]
            .as_str()
            .unwrap()
            .contains("<R011G4>200.00</R011G4>")
    );

    // The tax is paid from СЕА in March.
    let vat_tax = w.t.by_code("tax", "vat");
    let pay = w.t.post_doc(
        "cash.bank_payment",
        org,
        "2026-03-20",
        json!({"bankAccount": w.sea, "operation": "TAX_PAYMENT", "tax": vat_tax, "amount": "100"}),
        json!({}),
    );
    assert_eq!(
        w.entries_of(pay, "primary"),
        vec![tr("641", "315", "100.00")]
    );

    // Everything settles: 641 (ПДВ) 200 − 100 − 100 = 0; 643 +200 (advance) − 200 (shipment) = 0;
    // 644 100 − 100 = 0; 361 and 681 are closed by the offset.
    for acc in ["643", "644", "361", "681"] {
        assert_eq!(w.net(acc, "2026-03-31"), Amount::ZERO, "{acc}");
    }
    assert_eq!(w.net_sub("641", vat_tax, "2026-03-31"), Amount::ZERO);
    // Current account 100 000 + 1 200 − 200 = 101 000.00; СЕА 200 − 100 = 100.00.
    assert_eq!(w.bank_balance("2026-03-31"), a("101000.00"));
    let tb = w.t.trial_balance(org, "2026-01-01", "2026-03-31");
    assert_eq!(tb.total("closeDr"), tb.total("closeCr"));
}
