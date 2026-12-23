//! Catalogs over RPC: CRUD, validation, hierarchy, organization scope, search, deletion marks,
//! seeded reference data.

use engine::prelude::*;
use engine::testing::TestApp;
use engine::testing::TestFields;
use pretty_assertions::assert_eq;

#[test]
fn seeded_reference_data() {
    let mut t = TestApp::new();
    let currencies = t.ok("catalog.list", json!({"type": "currency"}));
    let codes: Vec<&str> = currencies["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["code"].as_str().unwrap())
        .collect();
    // Ordered by name: Гривня, Долар США, Євро.
    assert_eq!(codes, vec!["UAH", "USD", "EUR"]);
    let taxes = t.ok("catalog.list", json!({"type": "tax"}));
    assert_eq!(taxes["total"], 5);
    let vat = t.read(|ctx| ctx.require_catalog_by_code("tax", "vat"));
    assert_eq!(vat.data.get_str("account").unwrap(), "641");
    let units = t.ok(
        "catalog.list",
        json!({"type": "unit", "search": "кілограм"}),
    );
    assert_eq!(units["items"][0]["name"], "кг");
    assert_eq!(units["items"][0]["data"]["kspovo"], "0301");
    assert!(
        t.ok("catalog.list", json!({"type": "expense_item"}))["total"]
            .as_i64()
            .unwrap()
            >= 10
    );
    assert!(
        t.ok("catalog.list", json!({"type": "cash_flow_item"}))["total"]
            .as_i64()
            .unwrap()
            >= 10
    );
    let accounts = t.ok("meta.accounts", json!({}));
    assert!(accounts.as_array().unwrap().len() > 250);
    let found = t.ok("meta.accounts", json!({"search": "36"}));
    let codes: Vec<&str> = found
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["code"].as_str().unwrap())
        .collect();
    assert_eq!(codes, vec!["36", "361", "362", "363"]);
    assert_eq!(found[0]["isLeaf"], false);
    assert_eq!(found[1]["kind"], "AP");
    assert_eq!(found[1]["subconto"], json!(["counterparty", "contract"]));
    let by_name = t.ok("meta.accounts", json!({"search": "торгова націнка"}));
    assert_eq!(by_name[0]["code"], "285");
}

#[test]
fn save_get_update_and_auto_code() {
    let mut t = TestApp::new();
    let saved = t.ok(
        "catalog.save",
        json!({"type": "counterparty", "item": {"name": " ТОВ «Альфа» ", "data": {"kind": "LEGAL", "edrpou": "12345678"}}}),
    );
    assert_eq!(saved["name"], "ТОВ «Альфа»", "names are trimmed");
    assert_eq!(saved["code"], "00001");
    assert_eq!(saved["data"]["kind$"], "Юридична особа");
    let id = saved["id"].clone();
    let got = t.ok("catalog.get", json!({"type": "counterparty", "id": id}));
    assert_eq!(got["data"]["edrpou"], "12345678");
    let updated = t.ok(
        "catalog.save",
        json!({"type": "counterparty", "item": {"id": id, "name": "ТОВ «Альфа-Плюс»",
               "data": {"kind": "LEGAL", "edrpou": "12345678", "kind$": "ignored display value"}}}),
    );
    assert_eq!(updated["name"], "ТОВ «Альфа-Плюс»");
    assert_eq!(updated["code"], "00001", "code is kept on update");
    assert_eq!(updated["data"]["kind$"], "Юридична особа");
    let stored = t.read(|ctx| ctx.catalog_item(&Id::parse(id.as_str().unwrap()).unwrap()));
    assert!(
        !stored.data.contains_key("kind$"),
        "display fields are not stored"
    );
    let second = t.ok(
        "catalog.save",
        json!({"type": "counterparty", "item": {"name": "Бета", "data": {"kind": "LEGAL"}}}),
    );
    assert_eq!(second["code"], "00002");
    // wrong type in catalog.get
    let err = t.err("catalog.get", json!({"type": "item", "id": id}));
    assert_eq!(err.code, 1004);
}

#[test]
fn validation_messages() {
    let mut t = TestApp::new();
    let err = t.err(
        "catalog.save",
        json!({"type": "counterparty", "item": {"name": "", "data": {}}}),
    );
    assert_eq!(err.code, 1001);
    let msgs: Vec<(&str, &str)> = err.data["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| (m["field"].as_str().unwrap(), m["message"].as_str().unwrap()))
        .collect();
    assert_eq!(msgs, vec![("name", "Не заповнено поле «Назва»")]);
    // Metadata defaults are applied on creation.
    let created = t.ok(
        "catalog.save",
        json!({"type": "counterparty", "item": {"name": "Без виду"}}),
    );
    assert_eq!(created["data"]["kind"], "LEGAL");
    let err = t.err(
        "catalog.save",
        json!({"type": "counterparty", "item": {"name": "X", "data": {"kind": ""}}}),
    );
    assert_eq!(
        err.data["messages"][0],
        json!({"field": "data.kind", "message": "Не заповнено поле «Вид»", "code": "REQUIRED", "rule": "required", "params": null, "pointer": "/data/kind"})
    );
    let err = t.err(
        "catalog.save",
        json!({"type": "counterparty", "item": {"name": "X", "data": {"kind": "alien"}}}),
    );
    assert_eq!(
        err.data["messages"][0]["message"],
        "Поле «Вид»: недопустиме значення «alien»"
    );
    let err = t.err("catalog.save", json!({"type": "counterparty", "item": {"name": "X", "data": {"kind": "LEGAL", "edrpou": "123"}}}));
    assert_eq!(err.message, "Код ЄДРПОУ юридичної особи має містити 8 цифр");
    let err = t.err("catalog.save", json!({"type": "counterparty", "item": {"name": "X", "data": {"kind": "FOP", "edrpou": "12345678"}}}));
    assert_eq!(err.message, "РНОКПП фізичної особи має містити 10 цифр");
    let err = t.err("catalog.save", json!({"type": "counterparty", "item": {"name": "X", "data": {"kind": "LEGAL", "iban": "UA00 1234"}}}));
    assert_eq!(err.data["messages"][0]["field"], "data.iban");
    let ok = t.ok(
        "catalog.save",
        json!({"type": "counterparty", "item": {"name": "X", "data": {"kind": "LEGAL", "iban": "ua21 3223 1300 0002 6007 2335 6600 1"}}}),
    );
    assert_eq!(
        ok["data"]["iban"], "UA213223130000026007233566001",
        "IBAN is normalized"
    );
    let err = t.err("catalog.save", json!({"type": "counterparty", "item": {"name": "X", "data": {"kind": "LEGAL", "vatPayer": true}}}));
    assert_eq!(err.message, "Для платника ПДВ потрібно вказати ІПН");
    let err = t.err(
        "catalog.save",
        json!({"type": "nope", "item": {"name": "X"}}),
    );
    assert_eq!(err.code, 1004);
    let err = t.err("catalog.save", json!({"type": "item", "item": {"name": "Цукор", "data": {"kind": "GOODS", "uktzed": "17x"}}}));
    assert_eq!(err.data["messages"][0]["field"], "data.uktzed");
    let err = t.err(
        "catalog.save",
        json!({"type": "organization", "item": {"name": "ТОВ", "data": {"edrpou": "1234"}}}),
    );
    assert_eq!(err.data["messages"][0]["field"], "data.edrpou");
}

#[test]
fn counterparty_duplicates_by_edrpou() {
    let mut t = TestApp::new();
    t.ok("catalog.save", json!({"type": "counterparty", "item": {"name": "Альфа", "data": {"kind": "LEGAL", "edrpou": "11112222"}}}));
    let err = t.err("catalog.save", json!({"type": "counterparty", "item": {"name": "Альфа 2", "data": {"kind": "LEGAL", "edrpou": "11112222"}}}));
    assert_eq!(
        err.message,
        "Контрагент з кодом 11112222 уже існує: «Альфа»"
    );
    // A deleted duplicate does not block.
    let first = t.read(|ctx| ctx.catalog_items("counterparty", None))[0].id;
    t.ok(
        "catalog.markDeleted",
        json!({"type": "counterparty", "id": first, "mark": true}),
    );
    t.ok("catalog.save", json!({"type": "counterparty", "item": {"name": "Альфа 2", "data": {"kind": "LEGAL", "edrpou": "11112222"}}}));
}

/// The code is a form A search key: a duplicate written past the form's checks (by an import, a
/// seeder or a batch) is rejected by the key's partial `UNIQUE` index in that same statement, and
/// the error names the key field.
#[test]
fn a_duplicate_edrpou_past_the_form_is_refused_by_the_index_of_the_key() {
    let mut t = TestApp::new();
    t.ok("catalog.save", json!({"type": "counterparty", "item": {"name": "Альфа", "data": {"kind": "LEGAL", "edrpou": "11112222"}}}));
    let first = t.read(|ctx| ctx.catalog_items("counterparty", None))[0].id;
    let columns: Vec<String> = t
        .conn
        .prepare("SELECT name FROM pragma_table_info('pri_core_catalog_items') WHERE name <> 'id'")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    let columns = columns.join(", ");
    let copy = format!(
        "INSERT INTO pri_core_catalog_items(id, {columns}) \
         SELECT '00000000-0000-8000-8000-0000000000aa', {columns} FROM pri_core_catalog_items WHERE id = '{first}'"
    );
    let e = engine::testing::unguarded(|| t.conn.execute_batch(&copy)).unwrap_err();
    let e = format!("{:?}", engine::error::Error::from(e));
    assert!(
        e.contains("data.edrpou")
            && e.contains(
                "Таке значення вже має інший запис довідника (не позначений на вилучення)"
            ),
        "{e}"
    );
    // The form check reads the same key through its index.
    let plan: String = t
        .conn
        .query_row(
            &format!(
                "EXPLAIN QUERY PLAN SELECT name FROM pri_core_catalog_items WHERE id <> ?1 AND {} AND {} = ?2",
                engine::storage::tables::COUNTERPARTY_EDRPOU.condition,
                engine::storage::tables::COUNTERPARTY_EDRPOU.expr
            ),
            ["x", "11112222"],
            |r| r.get(3),
        )
        .unwrap();
    assert!(plan.contains("__ix_k_counterparty_edrpou"), "{plan}");
}

/// Every form A key of cards (a counterparty's ЄДРПОУ, an individual's РНОКПП): the key's query,
/// with the condition and expression texts from `store::keys`, uses the key's partial `UNIQUE`
/// index instead of scanning the catalog.
#[test]
fn every_key_of_a_card_is_read_by_its_index() {
    let t = TestApp::new();
    for key in engine::storage::tables::CARD_KEYS {
        let plan: String = t
            .conn
            .query_row(
                &format!(
                    "EXPLAIN QUERY PLAN SELECT name FROM pri_core_catalog_items WHERE id <> ?1 AND {} AND {} = ?2",
                    key.condition, key.expr
                ),
                ["x", "1234567890"],
                |r| r.get(3),
            )
            .unwrap();
        let index = engine::storage::tables::CATALOG_ITEMS.index(key.what);
        assert!(plan.contains(&index), "{}: {plan}", key.what);
    }
}

#[test]
fn code_uniqueness_within_type() {
    let mut t = TestApp::new();
    let err = t.err(
        "catalog.save",
        json!({"type": "currency", "item": {"code": "USD", "name": "Ще долар"}}),
    );
    assert_eq!(err.message, "Код «USD» уже використовується: «Долар США»");
    t.ok(
        "catalog.save",
        json!({"type": "currency", "item": {"code": "PLN", "name": "Злотий"}}),
    );
}

/// A currency card in an old database, saved before the ISO 4217 check, is read as it is (the card
/// and the list show the problem as a warning); only saving it again rejects it until the code is
/// fixed (the scenario `engine-data/currency-iso4217` checks the save).
#[test]
fn currency_of_an_old_base_with_a_code_outside_iso_4217() {
    let mut t = TestApp::new();
    let pln = t.ok(
        "catalog.save",
        json!({"type": "currency", "item": {"code": "PLN", "name": "Злотий", "data": {"numericCode": "985"}}}),
    );
    t.write(|ctx| {
        engine::testing::unguarded(|| {
            ctx.test_conn().execute_batch(
                "UPDATE pri_core_catalog_items SET code = 'pln' WHERE type = 'currency' AND code = 'PLN'",
            )
        })?;
        Ok(())
    });
    let id = pln["id"].clone();
    let card = t.ok("catalog.get", json!({"type": "currency", "id": id}));
    assert_eq!(card["code"], "pln");
    assert_eq!(
        card["warnings"],
        json!([{"field": "code", "message": "Код валюти «pln» не входить до ISO 4217: літерний код пишуть великими літерами — PLN",
                "code": "engine.currency_code_not_iso4217",
                "fix": {"kind": "ACTION", "target": "CATALOG", "object": "currency",
                        "how": "Вкажіть у картці валюти літерний і цифровий коди за ISO 4217"}}])
    );
    let list = t.ok(
        "catalog.list",
        json!({"type": "currency", "search": "Злотий"}),
    );
    assert_eq!(list["items"][0]["code"], "pln");
    // A contract in it is still saved and read: the check is on the card of the currency.
    let org = t.org("ТОВ «Імпорт»");
    let cp = t.counterparty("Варшавський постачальник");
    let contract = t.ok(
        "catalog.save",
        json!({"type": "contract", "item": {"name": "Контракт PLN", "data": {"org": org, "counterparty": cp, "kind": "PURCHASE", "currency": id}}}),
    );
    let contract = t.ok(
        "catalog.get",
        json!({"type": "contract", "id": contract["id"]}),
    );
    assert_eq!(contract["data"]["currency"], id);
    // The card itself is saved only with the code fixed.
    let mut item = card.clone();
    item["name"] = json!("Польський злотий");
    let err = t.err("catalog.save", json!({"type": "currency", "item": item}));
    assert_eq!(
        err.data["messages"][0]["message"],
        "Код валюти «pln» не входить до ISO 4217: літерний код пишуть великими літерами — PLN"
    );
    item["code"] = json!("PLN");
    let saved = t.ok("catalog.save", json!({"type": "currency", "item": item}));
    assert_eq!(saved["code"], "PLN");
    assert!(saved.get("warnings").is_none(), "{saved}");
}

/// A currency card in an old database whose letter code is not three Latin letters (saved before
/// the ISO 4217 check): money and settlements in it are not posted, because amounts in a currency
/// are typed (`CurAmount`), and the error says where to fix the code. Otherwise such a holder would
/// move numbers without a currency. The case format cannot plant a card that the save rejects, so
/// this is a Rust test.
#[test]
fn money_in_a_currency_outside_iso_4217_of_an_old_base_is_not_posted() {
    let mut t = TestApp::new();
    let org = t.org("ТОВ «Імпорт»");
    t.ok(
        "catalog.save",
        json!({"type": "currency", "item": {"code": "PLN", "name": "Злотий", "data": {"numericCode": "985"}}}),
    );
    let bank = t.bank_account(org, "Рахунок у злотих", "PLN", json!({}));
    let pln = t.currency("PLN");
    t.write(|ctx| {
        engine::testing::unguarded(|| {
            ctx.test_conn().execute_batch(
                "UPDATE pri_core_catalog_items SET code = 'ЗЛТ' WHERE type = 'currency' AND code = 'PLN'",
            )
        })?;
        Ok(())
    });
    let doc = t.doc_json(
        "opening_balance",
        org,
        "2025-12-31",
        json!({}),
        json!({"cash": [{"kind": "BANK", "bankAccount": bank, "currency": pln,
                         "amount": "4100", "curAmount": "1000"}]}),
    );
    let err = t.err("doc.save", json!({"doc": doc, "post": true}));
    let text = format!("{} {}", err.message, err.data);
    assert!(
        text.contains("код валюти «ЗЛТ» має складатися з трьох латинських літер (ISO 4217)")
            && text.contains("довіднику «Валюти»"),
        "{text}"
    );
}

#[test]
fn hierarchy_groups_and_cycles() {
    let mut t = TestApp::new();
    let group = t.ok(
        "catalog.save",
        json!({"type": "item", "item": {"name": "Бакалія", "isGroup": true}}),
    );
    let sub = t.ok("catalog.save", json!({"type": "item", "item": {"name": "Цукор і сіль", "isGroup": true, "parent": group["id"]}}));
    let item = t.ok(
        "catalog.save",
        json!({"type": "item", "item": {"name": "Цукор", "parent": sub["id"], "data": {"kind": "GOODS"}}}),
    );
    assert_eq!(item["parent$"], "Цукор і сіль");
    // Groups first, then items by name.
    let list = t.ok("catalog.list", json!({"type": "item"}));
    assert_eq!(list["items"][0]["isGroup"], true);
    let children = t.ok("catalog.list", json!({"type": "item", "parent": sub["id"]}));
    assert_eq!(children["total"], 1);
    // The parent must be a group of the same type.
    let err = t.err("catalog.save", json!({"type": "item", "item": {"name": "X", "parent": item["id"], "data": {"kind": "GOODS"}}}));
    assert_eq!(
        err.data["messages"][0]["message"],
        "Батьківська група не знайдена"
    );
    // A group cannot be moved into its own subgroup.
    let err = t.err(
        "catalog.save",
        json!({"type": "item", "item": {"id": group["id"], "name": "Бакалія", "isGroup": true, "parent": sub["id"]}}),
    );
    assert_eq!(
        err.data["messages"][0]["message"],
        "Група не може бути вкладена сама в себе"
    );
    // Groups only in hierarchical catalogs.
    let err = t.err(
        "catalog.save",
        json!({"type": "warehouse", "item": {"name": "X", "isGroup": true}}),
    );
    assert_eq!(err.data["messages"][0]["field"], "isGroup");
    // groups skip required fields
    t.ok(
        "catalog.save",
        json!({"type": "counterparty", "item": {"name": "Покупці", "isGroup": true}}),
    );
}

/// A catalog whose name the server composes on save declares it in its metadata (`nameComputed`,
/// `nameHint`), so the client does not ask for the name. Other catalogs do not send the key.
#[test]
fn person_name_is_computed_by_the_server() {
    let mut t = TestApp::new();
    let meta = t.ok("meta.catalogTypes", json!({}));
    let of = |code: &str| {
        meta.as_array()
            .unwrap()
            .iter()
            .find(|m| m["code"] == code)
            .unwrap()
            .clone()
    };
    let person = of("person");
    assert_eq!(person["nameComputed"], true);
    assert_eq!(
        person["nameHint"],
        "Складається з прізвища, імені й по батькові"
    );
    // The client's check before saving does not ask for it either.
    assert_eq!(person["livr"]["item"]["name"], json!(["trim", "string"]));
    let counterparty = of("counterparty");
    assert!(counterparty.get("nameComputed").is_none());
    assert_eq!(
        counterparty["livr"]["item"]["name"],
        json!(["trim", "required", "string"])
    );
    assert!(counterparty.get("nameHint").is_none());
    // A card saved without a name gets one composed from its name fields.
    let saved = t.ok(
        "catalog.save",
        json!({"type": "person", "item": {"data": {
            "lastName": "Шевчук", "firstName": "Олена", "middleName": "Петрівна",
            "rnokpp": "3012345678"
        }}}),
    );
    assert_eq!(saved["name"], "Шевчук Олена Петрівна");
}

#[test]
fn org_scoped_catalogs() {
    let mut t = TestApp::new();
    let org1 = t.org("ТОВ «Перша»");
    let org2 = t.org("ТОВ «Друга»");
    let cp = t.counterparty("Контрагент");
    let meta = t.ok("meta.catalogTypes", json!({}));
    let contract_meta = meta
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["code"] == "contract")
        .unwrap();
    assert_eq!(contract_meta["orgScoped"], true);
    assert_eq!(contract_meta["fields"][0]["name"], "org");
    let err = t.err("catalog.save", json!({"type": "contract", "item": {"name": "Договір", "data": {"counterparty": cp, "kind": "SALE"}}}));
    assert_eq!(err.data["messages"][0]["field"], "data.org");
    t.contract(org1, engine::typed::Ref::new(cp), "SALE");
    t.contract(org1, engine::typed::Ref::new(cp), "PURCHASE");
    t.contract(org2, engine::typed::Ref::new(cp), "SALE");
    assert_eq!(
        t.ok("catalog.list", json!({"type": "contract", "org": org1}))["total"],
        2
    );
    assert_eq!(
        t.ok("catalog.list", json!({"type": "contract", "org": org2}))["total"],
        1
    );
    assert_eq!(
        t.ok("catalog.list", json!({"type": "contract"}))["total"],
        3
    );
    // The org filter is ignored for catalogs that are not org-scoped.
    assert_eq!(
        t.ok("catalog.list", json!({"type": "counterparty", "org": org1}))["total"],
        1
    );
    let c = t.ok("catalog.list", json!({"type": "contract", "org": org2}));
    assert_eq!(c["items"][0]["org"], json!(org2));
    assert_eq!(c["items"][0]["data"]["counterparty$"], "Контрагент");
    let err = t.err(
        "catalog.save",
        json!({"type": "contract", "item": {"name": "Д", "data": {"org": org1, "counterparty": cp, "kind": "SALE", "paymentDays": -1}}}),
    );
    assert_eq!(err.message, "Строк оплати не може бути від'ємним");
}

/// «USD» typed in the choice of bank accounts finds the dollar accounts. The currency
/// is a reference of `searchBy`: it is found by the code and the name of the currency.
#[test]
fn search_finds_a_bank_account_by_its_currency() {
    let mut t = TestApp::new();
    let org = t.org("ТОВ «Тест»");
    let (uah, usd) = (t.currency("UAH"), t.currency("USD"));
    for (name, iban, currency) in [
        ("Поточний", "UA413052990000026007000000101", uah),
        ("Валютний", "UA303052990000026007000000202", usd),
    ] {
        t.ok(
            "catalog.save",
            json!({"type": "bank_account", "item": {"name": name, "data": {
                "org": org, "iban": iban, "currency": currency, "kind": "CURRENT"}}}),
        );
    }
    for search in ["USD", "usd", "долар"] {
        let found = t.ok(
            "catalog.list",
            json!({"type": "bank_account", "org": org, "search": search}),
        );
        assert_eq!(found["total"], 1, "{search}");
        assert_eq!(found["items"][0]["name"], "Валютний", "{search}");
    }
    // The text fields are still searched: the IBAN finds the hryvnia account.
    let by_iban = t.ok(
        "catalog.list",
        json!({"type": "bank_account", "org": org, "search": "000101"}),
    );
    assert_eq!(by_iban["items"][0]["name"], "Поточний");
}

#[test]
fn search_paging_and_deletion_marks() {
    let mut t = TestApp::new();
    for name in [
        "Сонечко",
        "Сонячна долина",
        "Місяць",
        "ЗОРЯ",
        "зоряний шлях",
    ] {
        t.counterparty(name);
    }
    assert_eq!(
        t.ok(
            "catalog.list",
            json!({"type": "counterparty", "search": "СОН"})
        )["total"],
        2
    );
    assert_eq!(
        t.ok(
            "catalog.list",
            json!({"type": "counterparty", "search": "зоря"})
        )["total"],
        2
    );
    // Search also looks into data (EDRPOU).
    let any = t.read(|ctx| ctx.catalog_items("counterparty", None))[0].clone();
    let edrpou = any.data.get_str("edrpou").unwrap();
    assert_eq!(
        t.ok(
            "catalog.list",
            json!({"type": "counterparty", "search": edrpou})
        )["total"],
        1
    );
    let page = t.ok(
        "catalog.list",
        json!({"type": "counterparty", "limit": 2, "offset": 4}),
    );
    assert_eq!(page["total"], 5);
    assert_eq!(page["items"].as_array().unwrap().len(), 1);
    let marked = t.ok(
        "catalog.markDeleted",
        json!({"type": "counterparty", "id": any.id, "mark": true}),
    );
    assert_eq!(marked["deletionMark"], true);
    assert_eq!(
        t.ok("catalog.list", json!({"type": "counterparty"}))["total"],
        4
    );
    assert_eq!(
        t.ok(
            "catalog.list",
            json!({"type": "counterparty", "includeDeleted": true})
        )["total"],
        5
    );
    t.ok(
        "catalog.markDeleted",
        json!({"type": "counterparty", "id": any.id, "mark": false}),
    );
    assert_eq!(
        t.ok("catalog.list", json!({"type": "counterparty"}))["total"],
        5
    );
    let err = t.err(
        "catalog.markDeleted",
        json!({"type": "item", "id": any.id, "mark": true}),
    );
    assert_eq!(err.code, 1004);
}

#[test]
fn catalog_changes_and_audit() {
    let mut t = TestApp::new();
    t.changes.clear();
    let id = t.counterparty("Альфа");
    assert_eq!(t.changes[0].entity, "CATALOG");
    assert_eq!(t.changes[0].action, "SAVED");
    assert_eq!(t.changes[0].id, id.to_string());
    let audit: i64 = t.read(|ctx| {
        Ok(ctx.test_conn().query_row(
            "SELECT COUNT(*) FROM pri_core_audit_entries WHERE entity = 'CATALOG' AND entity_id = ?1",
            [id],
            |r| r.get(0),
        )?)
    });
    assert_eq!(audit, 1);
}

#[test]
fn organization_codes_of_the_statements_and_branch_numbers_are_validated() {
    let mut t = TestApp::new();
    let save = |t: &mut TestApp, data: Value| {
        t.call(
            "catalog.save",
            json!({"type": "organization", "item": {"name": "ТОВ «Коди»", "data": data}}),
        )
    };
    let base = json!({"edrpou": "12345678", "taxSystem": "GENERAL"});
    let with = |extra: Value| {
        let mut d = base.clone();
        for (k, v) in extra.as_object().unwrap() {
            d[k] = v.clone();
        }
        d
    };
    let saved = save(
        &mut t,
        with(
            json!({"katottg": "UA80000000000093317", "territory": "м. Київ", "kopfg": "240",
                    "legalForm": "Товариство з обмеженою відповідальністю", "kved": "46.37",
                    "kvedName": "Оптова торгівля кавою, чаєм, какао та прянощами",
                    "employees": 5, "phone": "+380 44 000 00 00", "branchCode": "12"}),
        ),
    )
    .unwrap();
    assert_eq!(saved["data"]["employees"], 5);
    let fields = |e: engine::testing::RpcError| -> Vec<String> {
        e.data["messages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["field"].as_str().unwrap().to_string())
            .collect()
    };
    let e = save(
        &mut t,
        with(
            json!({"katottg": "UA8000000000009331", "kopfg": "24", "kved": "46.3",
                    "branchCode": "1A"}),
        ),
    )
    .unwrap_err();
    assert_eq!(
        fields(e),
        // The КАТОТТГ is a code of a core type (`kernel::Katottg`, `xml_tag = "HKATOTTG"`): its
        // error text comes from the type, which is checked after the card rules.
        vec!["data.kopfg", "data.kved", "data.branchCode", "data.katottg"]
    );
    let e = save(&mut t, with(json!({"employees": -1}))).unwrap_err();
    assert_eq!(fields(e), vec!["data.employees"]);
    // The branch number of a counterparty.
    let e = t
        .call(
            "catalog.save",
            json!({"type": "counterparty", "item": {"name": "ТОВ «Філія»",
                   "data": {"kind": "LEGAL", "branchCode": "філія 2"}}}),
        )
        .unwrap_err();
    assert_eq!(fields(e), vec!["data.branchCode"]);
}

/// The cost of the search rule on a large catalog: the old query (`ulower … LIKE`,
/// ranks 0–3) and the new one (`usearch … LIKE … ESCAPE`, ranks 0–4) over 50 000 classifier-like
/// rows with three `searchBy` columns. A measurement, not a check:
/// `cargo test -p engine --test it -- --ignored search_cost --nocapture`.
#[test]
#[ignore]
fn search_cost_on_a_large_catalog() {
    use std::time::Instant;
    let conn = store::open_in_memory().unwrap();
    store::profile::install_functions(&conn, engine::catalog::SQL_FUNCTIONS).unwrap();
    conn.execute_batch(
        "CREATE TABLE pri_core_catalog_items (id INTEGER PRIMARY KEY, type TEXT, code TEXT, name TEXT,
         data TEXT, is_group INTEGER DEFAULT 0, deletion_mark INTEGER DEFAULT 0);
         CREATE INDEX pri_core_catalog_items__ix_type ON pri_core_catalog_items(type);",
    )
    .unwrap();
    let words = [
        "Комп'ютерне",
        "програмування",
        "обʼєднання",
        "Виробництво",
        "об’єктів",
        "торгівля",
        "Діяльність",
        "консультування",
        "ремонт",
        "пов'язана",
    ];
    {
        let tx = conn.unchecked_transaction().unwrap();
        let mut stmt = tx
            .prepare(
                "INSERT INTO pri_core_catalog_items (type, code, name, data) VALUES ('big', ?1, ?2, ?3)",
            )
            .unwrap();
        for i in 0..50_000usize {
            let w = |k: usize| words[(i / k) % words.len()];
            let name = format!("{} {} {} {i}", w(1), w(7), w(13));
            let data = json!({"groupName": format!("{} {}", w(3), w(11)), "edrpou": format!("{:08}", i * 7919 % 100_000_000), "fullName": name.to_uppercase()});
            stmt.execute(rusqlite::params![
                format!("{}.{:02}", i / 100, i % 100),
                name,
                data.to_string()
            ])
            .unwrap();
        }
        drop(stmt);
        tx.commit().unwrap();
    }
    let cols = ["groupName", "edrpou", "fullName"];
    let old = {
        let c: Vec<String> = cols
            .iter()
            .map(|f| format!("ulower(COALESCE(json_extract(data, '$.{f}'), ''))"))
            .collect();
        let any = |op: &str, v: &str| {
            std::iter::once("ulower(name)".to_string())
                .chain(c.iter().cloned())
                .map(|x| format!("{x} {op} {v}"))
                .collect::<Vec<_>>()
                .join(" OR ")
        };
        format!(
            "SELECT id FROM pri_core_catalog_items WHERE type = 'big' AND (ulower(code) LIKE ?1 OR {})
             ORDER BY CASE WHEN ulower(code) = ?2 THEN 0 WHEN {} THEN 1
             WHEN ulower(code) LIKE ?3 OR {} THEN 2 ELSE 3 END, is_group DESC, ukey(name), id
             LIMIT 8",
            any("LIKE", "?1"),
            any("=", "?2"),
            any("LIKE", "?3")
        )
    };
    let new = {
        let c: Vec<String> = cols
            .iter()
            .map(|f| format!("usearch(COALESCE(json_extract(data, '$.{f}'), ''))"))
            .collect();
        let any =
            |f: &dyn Fn(&str) -> String| c.iter().map(|x| f(x)).collect::<Vec<_>>().join(" OR ");
        format!(
            "SELECT id FROM pri_core_catalog_items WHERE type = 'big' AND (usearch(code) LIKE ?1 ESCAPE '\\'
             OR usearch(name) LIKE ?1 ESCAPE '\\' OR {})
             ORDER BY CASE WHEN usearch(code) = ?2 THEN 0 WHEN usearch(name) = ?2 OR {} THEN 1
             WHEN usearch(code) LIKE ?3 ESCAPE '\\' OR usearch(name) LIKE ?3 ESCAPE '\\' THEN 2
             WHEN {} THEN 3 ELSE 4 END, is_group DESC, ukey(name), id LIMIT 8",
            any(&|x| format!("{x} LIKE ?1 ESCAPE '\\'")),
            any(&|x| format!("{x} = ?2")),
            any(&|x| format!("{x} LIKE ?3 ESCAPE '\\'"))
        )
    };
    for (label, sql) in [("old", &old), ("new", &new)] {
        let plan: Vec<String> = conn
            .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
            .unwrap()
            .query_map(rusqlite::params!["%a%", "a", "a%"], |r| {
                r.get::<_, String>(3)
            })
            .unwrap()
            .map(Result::unwrap)
            .collect();
        println!("{label} plan: {plan:?}");
    }
    // Old and new in turns, the best of 7 runs each: the machine is shared.
    for typed in ["Комп'ютерне", "обʼєднання", "12.3", "zzz"] {
        let t = typed.to_lowercase();
        let args = [
            (&old, format!("%{t}%"), t.clone(), format!("{t}%")),
            (
                &new,
                kernel::search::like_contains(typed),
                kernel::search::fold(typed),
                kernel::search::like_prefix(typed),
            ),
        ];
        let mut best = [std::time::Duration::MAX; 2];
        let mut found = [0usize; 2];
        for _ in 0..7 {
            for (k, (sql, contains, exact, prefix)) in args.iter().enumerate() {
                let mut stmt = conn.prepare_cached(sql).unwrap();
                let start = Instant::now();
                found[k] = stmt
                    .query_map(rusqlite::params![contains, exact, prefix], |r| {
                        r.get::<_, i64>(0)
                    })
                    .unwrap()
                    .count();
                best[k] = best[k].min(start.elapsed());
            }
        }
        println!(
            "«{typed}»: old {:?} ({} rows), new {:?} ({} rows)",
            best[0], found[0], best[1], found[1]
        );
    }
    // The whole method on the real КВЕД (615 classes), the list under a field (8 rows).
    let mut t = TestApp::new();
    for typed in ["Компʼютерне", "Комп", "62"] {
        let mut best = std::time::Duration::MAX;
        for _ in 0..7 {
            let start = Instant::now();
            t.ok(
                "catalog.list",
                json!({"type": "kved", "search": typed, "limit": 8}),
            );
            best = best.min(start.elapsed());
        }
        println!("catalog.list kved «{typed}»: {best:?}");
    }
}

/// Item data that is not a JSON object (the database itself rejects text that is not JSON) is a
/// damaged row: the read fails with an error that says in words what is damaged, instead of
/// returning an item without data; the message quotes neither the stored text nor the parser.
#[test]
fn damaged_data_of_an_item_is_an_error_in_words() {
    let mut t = TestApp::new();
    let saved = t.ok(
        "catalog.save",
        json!({"type": "counterparty", "item": {"name": "ТОВ «Альфа»", "data": {"kind": "LEGAL"}}}),
    );
    let id = saved["id"].as_str().unwrap().to_string();
    t.write(|ctx| {
        engine::testing::unguarded(|| {
            ctx.test_conn().execute(
                r#"UPDATE pri_core_catalog_items SET data = '["таємне"]' WHERE id = ?1"#,
                [&id],
            )
        })?;
        Ok(())
    });
    let err = t.err("catalog.get", json!({"type": "counterparty", "id": id}));
    assert!(
        err.message
            .contains("пошкоджений запис бази (дані елемента довідника)"),
        "{}",
        err.message
    );
    assert!(!err.message.contains("таємне"), "{}", err.message);
    assert!(!err.message.contains("Conversion error"), "{}", err.message);
}

/// Catalog search matches substrings (as in BAS/1С): «банк» finds «ПриватБанк» and «Ощадбанк»
/// through the index of substrings of the cards' searched texts (`catalog::texts`), with a name
/// that starts with it ranked above them. A word of 1–2 characters matches only the start of a word
/// («ба» finds «Банк Альянс», not «ПриватБанк»). A rename updates the card in the index within the
/// save's transaction, and `searchBy` (ЄДРПОУ) is searched through the same index.
#[test]
fn the_search_finds_a_word_inside_a_name_by_the_index_of_the_texts() {
    let mut t = TestApp::new();
    for (name, edrpou) in [
        ("ПриватБанк", "14360570"),
        ("Банк Альянс", "14360571"),
        ("ТОВ «Ромашка»", "30000001"),
        ("Ощадбанк", "00032129"),
    ] {
        t.ok(
            "catalog.save",
            json!({"type": "counterparty", "item": {"name": name, "data": {"kind": "LEGAL", "edrpou": edrpou}}}),
        );
    }
    let found = |t: &mut TestApp, search: &str| -> Vec<String> {
        t.ok(
            "catalog.list",
            json!({"type": "counterparty", "search": search}),
        )["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["name"].as_str().unwrap().to_string())
            .collect()
    };
    // The name that starts with the text (rank 2), then those that contain it (rank 5) by name.
    assert_eq!(
        found(&mut t, "банк"),
        ["Банк Альянс", "Ощадбанк", "ПриватБанк"]
    );
    assert_eq!(found(&mut t, "БАНК альянс"), ["Банк Альянс"]);
    assert_eq!(found(&mut t, "ба"), ["Банк Альянс"]);
    assert_eq!(found(&mut t, "ро"), ["ТОВ «Ромашка»"]);
    assert_eq!(found(&mut t, "1436057"), ["Банк Альянс", "ПриватБанк"]);
    assert_eq!(found(&mut t, "кредит"), Vec::<String>::new());
    // On a rename, the text index follows the card in the same transaction.
    let id = t
        .read(|ctx| ctx.catalog_items("counterparty", None))
        .into_iter()
        .find(|c| c.name == "ТОВ «Ромашка»")
        .unwrap()
        .id;
    t.ok(
        "catalog.save",
        json!({"type": "counterparty", "item": {"id": id, "name": "Кредитна спілка", "data": {"kind": "LEGAL", "edrpou": "30000001"}}}),
    );
    assert_eq!(found(&mut t, "кредит"), ["Кредитна спілка"]);
    assert_eq!(found(&mut t, "ромашк"), Vec::<String>::new());
    for d in engine::storage::tiers::check_base(&t.app, &t.conn).unwrap() {
        assert!(d.is_sound(), "{d:?}");
    }
}
