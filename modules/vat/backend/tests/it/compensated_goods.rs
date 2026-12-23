//! Reading the goods bought with a compensated credit (п. 198.5 ПКУ) of some items by the incoming
//! tax invoice keys (`rows.item`, `creditUsage`) gives those of every invoice filtered to these
//! items: an invoice without the item, one of another use (blank), one after the date, the rows of
//! two items in one invoice.

use std::collections::BTreeMap;

use crate::common;

use common::World;
use engine::prelude::*;
use mod_vat::invoices::queries::compensating::compensated_goods;
use pretty_assertions::assert_eq;

/// A registered incoming tax invoice of `rows` `(item, qty)` at 100 net, on its purchase.
fn invoice(w: &mut World, on: &str, number: &str, usage: Option<&str>, rows: &[(Id, &str)]) {
    let bought: Vec<(Id, &str, &str)> = rows.iter().map(|(i, q)| (*i, *q, "120")).collect();
    let receipt = w.buy(on, &bought);
    let mut header = json!({"counterparty": w.supplier, "contract": w.purchase,
        "supplierNumber": number, "supplierDate": on, "registrationDate": on});
    if let Some(u) = usage {
        header["creditUsage"] = json!(u);
    }
    let goods: Vec<Value> = rows
        .iter()
        .map(|(i, q)| json!({"item": i, "qty": q, "price": "100"}))
        .collect();
    let mut doc = w.t.doc_json(
        "vat.incoming_tax_invoice",
        w.org,
        on,
        header,
        json!({"goods": goods}),
    );
    doc["basedOn"] = json!(receipt);
    let saved = w.t.save_doc(doc, true);
    assert_eq!(saved["status"], "POSTED", "{saved}");
}

#[test]
fn the_goods_of_some_items_are_those_of_every_invoice_cut_to_them() {
    let mut w = World::on("2026-06-30");
    let (sugar, coffee, service, org) = (w.sugar, w.coffee, w.service, w.org);
    invoice(
        &mut w,
        "2026-03-04",
        "1",
        Some("EXEMPT"),
        &[(sugar, "10"), (coffee, "5")],
    );
    invoice(
        &mut w,
        "2026-03-10",
        "2",
        Some("NOT_OBJECT"),
        &[(coffee, "3")],
    );
    // Only in taxable supplies: no compensated credit.
    invoice(&mut w, "2026-03-12", "3", None, &[(sugar, "7")]);
    invoice(&mut w, "2026-04-02", "4", Some("EXEMPT"), &[(sugar, "2")]);
    invoice(&mut w, "2026-05-20", "5", Some("EXEMPT"), &[(service, "1")]);

    let stranger = Id::new();
    for through in ["2026-03-04", "2026-03-31", "2026-04-02", "2026-06-30"] {
        let through = engine::testing::date(through);
        let all = w.t.read(|ctx| compensated_goods(ctx, &org, through, None));
        for items in [
            vec![sugar],
            vec![coffee],
            vec![service],
            vec![sugar, coffee],
            vec![sugar, coffee, service, stranger],
            vec![stranger],
            vec![],
        ] {
            let want: BTreeMap<_, _> = all
                .iter()
                .filter(|(i, _)| items.contains(i))
                .map(|(i, v)| (*i, v.clone()))
                .collect();
            let have =
                w.t.read(|ctx| compensated_goods(ctx, &org, through, Some(&items)));
            assert_eq!(have, want, "товари {items:?} по {through}");
        }
    }
    // The whole read itself: sugar 10 (03.03) and 2 (04.02), coffee 5 and 3, the service 1.
    let all =
        w.t.read(|ctx| compensated_goods(ctx, &org, engine::testing::date("2026-06-30"), None));
    assert_eq!(all[&sugar].len(), 2, "{all:?}");
    assert_eq!(all[&coffee].len(), 2, "{all:?}");
    assert_eq!(all.get(&service).map(Vec::len), Some(1), "{all:?}");
}
