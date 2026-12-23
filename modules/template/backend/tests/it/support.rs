//! The test application and the objects of a typical case: an organization (the custodian), an
//! owner, two items and a storage place with its materially responsible person.

use engine::prelude::*;
use engine::testing::TestApp;
use mod_template::TemplateModule;

/// The module on the core: the engine, the print forms, the template.
pub fn app() -> TestApp {
    TestApp::builder()
        .platform(print::PrintModule)
        .module(TemplateModule)
        .build()
}

/// The objects of a case.
pub struct World {
    pub t: TestApp,
    pub org: Id,
    pub owner: Id,
    pub wheat: Id,
    pub bags: Id,
    pub place: Id,
}

/// The organization, the owner «ТОВ «Агрохолдинг Поділля»», the items «Пшениця 3 класу» (kg)
/// and «Мішки поліпропіленові» (pcs), the place «Склад № 2» with its storekeeper.
pub fn world() -> World {
    world_on(app())
}

/// The objects of a case on the application `t` (the template with other modules of a test).
pub fn world_on(mut t: TestApp) -> World {
    let org = t.org("ТОВ «Елеватор Тест»");
    let owner = t.catalog(
        "counterparty",
        "ТОВ «Агрохолдинг Поділля»",
        json!({"kind": "LEGAL", "edrpou": "43100000"}),
    );
    let kg = t.unit("kg");
    let pcs = t.unit("pcs");
    let wheat = t.catalog(
        "item",
        "Пшениця 3 класу",
        json!({"kind": "GOODS", "unit": kg}),
    );
    let bags = t.catalog(
        "item",
        "Мішки поліпропіленові",
        json!({"kind": "GOODS", "unit": pcs}),
    );
    let storekeeper = t.catalog("position", "Комірник", json!({}));
    let keeper = t.employee(
        org,
        "Коваленко Ірина Петрівна",
        json!({"position": storekeeper}),
    );
    let place = t.catalog(
        "template.item",
        "Склад № 2",
        json!({"org": org, "address": "м. Вінниця, вул. Складська, 2", "responsible": keeper}),
    );
    World {
        t,
        org,
        owner,
        wheat,
        bags,
        place,
    }
}

/// A line of an act: item, quantity, price.
pub type Line<'a> = (Id, &'a str, &'a str);

/// The JSON of an operation.
pub fn operation(w: &World, date: &str, kind: &str, lines: &[Line<'_>]) -> Value {
    let goods: Vec<Value> = lines
        .iter()
        .map(|(item, qty, price)| json!({"item": item, "qty": qty, "price": price}))
        .collect();
    w.t.doc_json(
        "template.operation",
        w.org,
        date,
        json!({"kind": kind, "counterparty": w.owner, "place": w.place}),
        json!({"goods": goods}),
    )
}

/// Saves and posts an operation; its id.
#[track_caller]
pub fn post(w: &mut World, date: &str, kind: &str, lines: &[Line<'_>]) -> Id {
    let doc = operation(w, date, kind, lines);
    let v = w.t.save_doc(doc, true);
    Id::parse(v["id"].as_str().expect("id")).expect("an id")
}

/// The receipt of 05.03.2026: 12 000 kg of wheat × 8,50 = 102 000,00 and 400 bags × 6,25 =
/// 2 500,00, for a total of 104 500,00.
pub fn receipt(w: &mut World) -> Id {
    let (wheat, bags) = (w.wheat, w.bags);
    post(
        w,
        "2026-03-05",
        "RECEIPT",
        &[(wheat, "12000", "8.50"), (bags, "400", "6.25")],
    )
}

pub fn a(s: &str) -> Amount {
    s.parse().expect("an amount")
}

pub fn q(s: &str) -> Qty {
    s.parse().expect("a quantity")
}

/// `(field, message)` of a 1001, in the order of the answer.
#[track_caller]
pub fn fields(err: &engine::testing::RpcError) -> Vec<(String, String)> {
    assert_eq!(err.code, 1001, "{}", err.message);
    err.data["messages"]
        .as_array()
        .expect("messages")
        .iter()
        .map(|m| {
            (
                m["field"].as_str().unwrap_or("").to_string(),
                m["message"].as_str().unwrap_or("").to_string(),
            )
        })
        .collect()
}
