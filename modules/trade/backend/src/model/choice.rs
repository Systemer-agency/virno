//! Choice predicates of the trade module: `@itemsOfDoc` for the goods rows of returns and customs
//! declarations, `@foreignContract` for the receipt of a customs declaration.

use std::collections::HashSet;

use crate::documents::common::TradeHeader;
use engine::app::ChoicePredicates;
use engine::prelude::*;
use engine::typed::TypedRow;

use crate::documents::codes::PURCHASE_RECEIPT;
use crate::documents::common::{GOODS, SERVICES, UAH, contract_currency};

/// `@itemsOfDoc ← <document field>`: items of the goods and services rows of that document.
pub const ITEMS_OF_DOC: ChoicePredicate = ChoicePredicate {
    code: "itemsOfDoc",
    target: "item",
    label: "Є в документі-підставі",
    eval: items_of_doc,
    holds: item_of_doc,
};

/// `@foreignContract = true`: purchase receipts of imported goods, that is, under a contract in a
/// foreign currency or from a nonresident supplier (ввезення товарів, пп. «в» п. 185.1 ПКУ).
pub const FOREIGN_CONTRACT: ChoicePredicate = ChoicePredicate {
    code: "foreignContract",
    target: PURCHASE_RECEIPT,
    label: "Імпорт (валютний договір або нерезидент)",
    eval: foreign_receipts,
    holds: foreign_receipt,
};

/// Whether the argument asks for imports (`@foreignContract = true`, the default when blank) or
/// not; an argument that is not a flag is an error of the predicate.
fn wants_foreign(arg: &Value) -> Result<bool> {
    Ok(
        engine::fields::value::boolean(FOREIGN_CONTRACT.code, FOREIGN_CONTRACT.label, Some(arg))?
            // saturate: a blank argument is the default (imports, the doc above)
            .unwrap_or(true),
    )
}

fn arg_id(arg: &Value) -> Option<Id> {
    // saturate: an argument that is not an id restricts to no card
    arg.as_str().and_then(|s| s.parse().ok())
}

/// The items on the rows of the document `arg` (reads only that document, by its key).
fn items_of(ctx: &dyn engine::BoundedReads, arg: &Value) -> Result<HashSet<Id>> {
    let mut out = HashSet::new();
    let Some(id) = arg_id(arg) else {
        return Ok(out);
    };
    let Some(doc) = ctx.document_opt(&id)? else {
        return Ok(out);
    };
    for table in [GOODS, SERVICES] {
        for row in doc.rows(table) {
            if let Some(item) = row.get_id("item")? {
                out.insert(item);
            }
        }
    }
    Ok(out)
}

/// Whether [`ITEMS_OF_DOC`] holds for one item: checks the rows of the base document.
fn item_of_doc(ctx: &dyn engine::InteractiveReads, q: &engine::ChoiceHolds<'_>) -> Result<bool> {
    let engine::ChoiceHolds {
        org: _org,
        arg,
        on: _on,
        id,
    } = *q;
    Ok(items_of(ctx, arg)?.contains(id))
}

/// Whether [`FOREIGN_CONTRACT`] holds for one receipt: reads only that document, its counterparty
/// and contract (by their keys), not every receipt of the organization.
fn foreign_receipt(
    ctx: &dyn engine::InteractiveReads,
    q: &engine::ChoiceHolds<'_>,
) -> Result<bool> {
    let engine::ChoiceHolds {
        org,
        arg,
        on: _on,
        id,
    } = *q;
    let want = wants_foreign(arg)?;
    let Some(d) = ctx.document_opt(id)? else {
        return Ok(false);
    };
    if d.doc_type != PURCHASE_RECEIPT || d.org != *org {
        return Ok(false);
    }
    Ok(is_foreign_receipt(ctx, &d)? == want)
}

fn items_of_doc(
    ctx: &ReadCtx<'_>,
    _org: &Id,
    arg: &Value,
    _on: Option<Date>,
) -> Result<HashSet<Id>> {
    items_of(ctx, arg)
}

/// Whether a receipt is an import: the contract is in a foreign currency or the supplier is a
/// nonresident.
pub fn is_foreign_receipt(ctx: &dyn engine::BoundedReads, receipt: &Document) -> Result<bool> {
    if let Some(cp) = receipt.header.read(TradeHeader::F.counterparty)?
        && let Some(item) = ctx.catalog_item_opt(&cp.id())?
        && item
            .data
            .read(engine::core_catalogs::CounterpartyData::F.kind)?
            == Some(engine::core_catalogs::CounterpartyKind::Nonresident)
    {
        return Ok(true);
    }
    if let Some(c) = receipt.header.read(TradeHeader::F.contract)?
        && let Some(contract) = ctx.catalog_item_opt(&c.id())?
    {
        return Ok(contract_currency(ctx, &contract)? != UAH);
    }
    Ok(false)
}

fn foreign_receipts(
    ctx: &ReadCtx<'_>,
    org: &Id,
    arg: &Value,
    _on: Option<Date>,
) -> Result<HashSet<Id>> {
    let want = wants_foreign(arg)?;
    let docs = ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(vec![PURCHASE_RECEIPT.to_string()]),
        ..Default::default()
    })?;
    let mut out = HashSet::new();
    for d in docs {
        if is_foreign_receipt(ctx, &d)? == want {
            out.insert(d.id);
        }
    }
    Ok(out)
}

/// Registers the predicates of the module.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.contribute::<ChoicePredicates>(ITEMS_OF_DOC)
        .contribute::<ChoicePredicates>(FOREIGN_CONTRACT);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::documents::codes::PURCHASE_RECEIPT;
    use engine::testing::TestApp;

    fn receipt(
        t: &mut TestApp,
        contract_currency: Option<&str>,
        nonresident: bool,
    ) -> (Id, Id, Id) {
        let org = t.org("ТОВ «Тест»");
        let cp = t.counterparty("ТОВ «Постачальник»");
        if nonresident {
            t.ok(
                "catalog.save",
                json!({"type": "counterparty", "item": {"id": cp, "name": "Supplier Ltd", "data": {"kind": "NONRESIDENT"}}}),
            );
        }
        let contract = t.contract(org, engine::typed::Ref::new(cp), "PURCHASE");
        if let Some(code) = contract_currency {
            let currency = t.currency(code);
            t.ok(
                "catalog.save",
                json!({"type": "contract", "item": {"id": contract, "name": "Договір", "data": {
                    "org": org, "counterparty": cp, "kind": "PURCHASE", "currency": currency}}}),
            );
        }
        let goods = t.goods("Кава");
        let service = t.service("Доставка");
        let wh = t.warehouse("Склад");
        let doc = t.doc_json(
            PURCHASE_RECEIPT,
            org,
            "2026-03-02",
            json!({"counterparty": cp, "contract": contract, "warehouse": wh}),
            json!({"goods": [{"item": goods, "qty": "1", "price": "10"}],
                   "services": [{"item": service, "qty": "1", "price": "5", "expense": null}]}),
        );
        let saved = t.save_doc(doc, false);
        let id = Id::parse(saved["id"].as_str().unwrap()).unwrap();
        (org, id, goods)
    }

    #[test]
    fn items_of_doc_are_the_items_of_the_rows() {
        let mut t = TestApp::builder().module(crate::TradeModule).build();
        let (org, id, goods) = receipt(&mut t, None, false);
        let items = t.read(|ctx| items_of_doc(ctx, &org, &json!(id.to_string()), None));
        assert!(items.contains(&goods));
        assert_eq!(items.len(), 2);
        let none = t.read(|ctx| items_of_doc(ctx, &org, &Value::Null, None));
        assert!(none.is_empty());
    }

    #[test]
    fn a_receipt_in_hryvnias_from_a_resident_is_not_an_import() {
        let mut t = TestApp::builder().module(crate::TradeModule).build();
        let (org, id, _) = receipt(&mut t, None, false);
        assert!(
            !t.read(|ctx| foreign_receipts(ctx, &org, &json!(true), None))
                .contains(&id)
        );
        assert!(
            t.read(|ctx| foreign_receipts(ctx, &org, &json!(false), None))
                .contains(&id)
        );
    }

    #[test]
    fn a_receipt_under_a_currency_contract_is_an_import() {
        let mut t = TestApp::builder().module(crate::TradeModule).build();
        let (org, id, _) = receipt(&mut t, Some("USD"), false);
        assert!(
            t.read(|ctx| foreign_receipts(ctx, &org, &json!(true), None))
                .contains(&id)
        );
    }

    #[test]
    fn a_receipt_from_a_nonresident_is_an_import() {
        let mut t = TestApp::builder().module(crate::TradeModule).build();
        let (org, id, _) = receipt(&mut t, None, true);
        assert!(
            t.read(|ctx| foreign_receipts(ctx, &org, &json!(true), None))
                .contains(&id)
        );
    }
}
