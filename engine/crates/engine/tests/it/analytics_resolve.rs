//! A single mechanism of the core decomposes a side of an entry: whatever order a posting names the
//! values of a side in, the stored side is the same (the subconto slots, the cost object and the
//! set of dimensions). The account, the ceiling of the core and the rules of the organization place
//! the values, never their order.

use std::collections::{BTreeMap, BTreeSet};

use engine::prelude::*;
use engine::testing::{FnDocument, TestApp, TestFields};
use proptest::prelude::*;
use serde_json::json;

/// The values of the side, by kind: an expense item (a slot of 23 and 92), «Проєкт» (may be a cost
/// object), «Канал продажу» and «Регіон» (dimensions where the rules allow them).
const KINDS: [&str; 4] = ["expense_item", "user.t1", "user.t2", "user.t3"];
const FIELDS: [&str; 4] = ["fees", "project", "channel", "region"];

/// A document of two entries, Дт 23 Кт 631 and Дт 92 Кт 631, whose debits name the same four values
/// in the order given by its header field `order` («2,0,3,1»).
fn by_order() -> FnDocument {
    let mut meta = DocumentTypeMeta::new("test_resolve_order", "Тест", "Тести", "test")
        .writes_entries()
        .field(FieldMeta::string("order", "Порядок").required())
        .field(FieldMeta::reference("fees", "Стаття", "expense_item").required());
    for f in &FIELDS[1..] {
        meta = meta.field(FieldMeta::reference(f, f, "analytic_object").required());
    }
    FnDocument::new(meta, |ctx, doc| {
        let values: Vec<(&str, Id)> = KINDS
            .iter()
            .zip(FIELDS)
            .map(|(k, f)| Ok((*k, doc.header.req_id(f, f)?)))
            .collect::<Result<_>>()?;
        let order: Vec<usize> = doc
            .header
            .get_str("order")?
            .split(',')
            .map(|i| i.parse().map_err(|_| Error::internal("order")))
            .collect::<Result<_>>()?;
        let named: Vec<(&str, Id)> = order.iter().map(|&i| values[i]).collect();
        let chart = ctx.chart()?;
        let mut set = MovementSet::new();
        for account in ["23", "92"] {
            let e = GlEntry::new(account, "631", Amount::from_int(100)).dr_by_kind(&chart, &named);
            // What a posting reads of the entry before its write (a register of the settlements
            // derived from it): the content keeps it for the test.
            let read = format!("{:?}", e.dr_sub);
            set.entry(e.content(read));
        }
        Ok(set)
    })
}

/// The stored debit of an entry: the account, the slots, the cost object and the pairs of the set.
type Debit = (String, [Option<String>; 3], Option<Id>, Vec<(String, Id)>);

/// The stored debit of each entry of `doc`.
fn debits(t: &TestApp, doc: Id) -> Vec<Debit> {
    t.entries(doc)
        .into_iter()
        .map(|e| {
            let sides = t.read(|ctx| ctx.entry_sides(&e.entry));
            let pairs = sides
                .dr
                .analytics
                .iter()
                .map(|(k, v)| (k.as_str().to_string(), *v))
                .collect();
            (
                e.entry.dr.code().to_string(),
                e.entry.dr_sub.clone(),
                sides.dr.cost_object,
                pairs,
            )
        })
        .collect()
}

/// A database with the three user types, an object of each and the rules from 01.01.2026: «Проєкт»
/// and «Канал продажу» on 23 and 92, «Регіон» on 92 only.
fn base() -> (TestApp, Id, serde_json::Value) {
    let mut t = TestApp::builder()
        .configure(|m| {
            m.document(by_order());
        })
        .build();
    let org = t.org("ТОВ «Порядок»");
    for (name, cost_object) in [
        ("Проєкт", true),
        ("Канал продажу", false),
        ("Регіон", false),
    ] {
        t.ok(
            "catalog.save",
            json!({"type": "analytic_type", "item": {"name": name, "data": {
                "nameOne": name, "nameMany": name, "values": "OWN_LIST",
                "mayBeCostObject": cost_object}}}),
        );
    }
    let mut header = json!({"fees": t.by_code("expense_item", "bank_fees")});
    for (i, (field, name)) in FIELDS[1..]
        .iter()
        .zip(["Альфа", "Онлайн", "Київ"])
        .enumerate()
    {
        let saved = t.ok(
            "catalog.save",
            json!({"type": "analytic_object", "item": {"name": name,
                "subtype": format!("user.t{}", i + 1), "data": {"org": org}}}),
        );
        header[*field] = saved["id"].clone();
    }
    let allowed = |masks: &[&str]| {
        masks
            .iter()
            .map(|m| json!({"mask": m, "presence": "ALLOWED"}))
            .collect::<Vec<_>>()
    };
    t.ok(
        "analytics.rule.set",
        json!({"org": org, "validFrom": "2026-01-01", "rules": [
            {"analyticType": "user.t1", "enabled": true, "accounts": allowed(&["23", "92"])},
            {"analyticType": "user.t2", "enabled": true, "accounts": allowed(&["23", "92"])},
            {"analyticType": "user.t3", "enabled": true, "accounts": allowed(&["92"])},
        ]}),
    );
    (t, org, header)
}

fn post(t: &mut TestApp, org: Id, header: &serde_json::Value, order: &[usize]) -> Id {
    let mut h = header.clone();
    h["order"] = json!(
        order
            .iter()
            .map(usize::to_string)
            .collect::<Vec<_>>()
            .join(",")
    );
    t.post_doc("test_resolve_order", org, "2026-03-10", h, json!({}))
}

/// How the rules place the values: on 23, «Проєкт» is the cost object and «Канал продажу» a
/// dimension («Регіон» is not allowed there); on 92 there is no cost object (its ceiling takes only
/// dimensions) and all three are dimensions; the expense item is a slot on both.
#[test]
fn each_value_goes_where_the_account_and_the_rules_put_it() {
    let (mut t, org, header) = base();
    let id = post(&mut t, org, &header, &[0, 1, 2, 3]);
    let id_of = |f: &str| Id::parse(header[f].as_str().unwrap()).unwrap();
    let d = debits(&t, id);
    assert_eq!(d.len(), 2);
    let (on23, on92) = if d[0].0 == "23" {
        (&d[0], &d[1])
    } else {
        (&d[1], &d[0])
    };
    assert!(
        on23.1.contains(&Some(id_of("fees").to_string())),
        "{on23:?}"
    );
    assert_eq!(on23.2, Some(id_of("project")));
    assert_eq!(on23.3, vec![("user.t2".to_string(), id_of("channel"))]);
    assert!(
        on92.1.contains(&Some(id_of("fees").to_string())),
        "{on92:?}"
    );
    assert_eq!(on92.2, None);
    assert_eq!(
        on92.3,
        vec![
            ("user.t1".to_string(), id_of("project")),
            ("user.t2".to_string(), id_of("channel")),
            ("user.t3".to_string(), id_of("region")),
        ]
    );
}

/// A posting that reads the slots of an entry before writing it (the register of the settlements of
/// 661 by the employee, the debts by the counterparty) reads the slots that the entry is written
/// with: a value by kind fills its slot when it is given, so a register derived this way never
/// diverges from the books.
#[test]
fn the_slots_read_before_the_write_are_the_written_ones() {
    let (mut t, org, header) = base();
    let id = post(&mut t, org, &header, &[3, 1, 0, 2]);
    let entries = t.entries(id);
    assert_eq!(entries.len(), 2);
    for e in entries {
        assert_eq!(
            e.entry.content,
            format!("{:?}", e.entry.dr_sub),
            "{}",
            e.entry.dr.code()
        );
        assert!(
            e.entry.dr_sub.iter().any(Option::is_some),
            "{}",
            e.entry.dr.code()
        );
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(12))]

    /// The decomposition is deterministic: any order of the values of a side gives the same stored
    /// side as the order of the kinds.
    #[test]
    fn the_order_of_the_kinds_does_not_change_the_side(
        order in Just(vec![0usize, 1, 2, 3]).prop_shuffle(),
    ) {
        let (mut t, org, header) = base();
        let plain = post(&mut t, org, &header, &[0, 1, 2, 3]);
        let shuffled = post(&mut t, org, &header, &order);
        prop_assert_eq!(debits(&t, shuffled), debits(&t, plain));
    }
}

/// `doc.get` names the source of the values that a block «Аналітика» took by default
/// (`analyticsDefaults`): a value given by the rule of the organization is listed under the value's
/// path; a value the accountant entered himself is not listed.
#[test]
fn the_answer_names_the_values_taken_by_default() {
    let mut t = TestApp::new();
    let org = t.org("ТОВ «Типове»");
    t.ok(
        "catalog.save",
        json!({"type": "analytic_type", "item": {"name": "Проєкт", "data": {
            "nameOne": "Проєкт", "nameMany": "Проєкти", "values": "OWN_LIST",
            "mayBeCostObject": true}}}),
    );
    let object = |t: &mut TestApp, name: &str| {
        t.ok(
            "catalog.save",
            json!({"type": "analytic_object", "item": {"name": name, "subtype": "user.t1",
                "data": {"org": org}}}),
        )["id"]
            .clone()
    };
    let alpha = object(&mut t, "Альфа");
    let beta = object(&mut t, "Бета");
    t.ok(
        "analytics.rule.set",
        json!({"org": org, "validFrom": "2025-12-31", "rules": [{"analyticType": "user.t1",
            "enabled": true, "accounts": [{"mask": "23", "presence": "ALLOWED"}],
            "defaultValue": alpha}]}),
    );
    let doc = t.doc_json(
        "opening_balance",
        org,
        "2025-12-31",
        json!({}),
        json!({"accounts": [
            {"account": "23", "dr": "30000"},
            {"account": "23", "dr": "10000", "analytics": {"user.t1": beta}},
            {"account": "441", "cr": "40000"},
        ]}),
    );
    let saved = t.save_doc(doc, false);
    let got = t.ok("doc.get", json!({"id": saved["id"]}));
    assert_eq!(
        got["tables"]["accounts"][0]["analytics"]["user.t1"], alpha,
        "{got}"
    );
    let defaults = &got["analyticsDefaults"];
    assert_eq!(
        defaults["accounts[0].analytics.user.t1"],
        json!({"source": "RULE", "label": "за правилом організації"}),
        "{defaults}"
    );
    assert!(
        defaults.get("accounts[1].analytics.user.t1").is_none(),
        "{defaults}"
    );
    // The rule does not allow the type on 441, so its row takes no default and no hint.
    assert!(
        got["tables"]["accounts"][2]["analytics"]
            .get("user.t1")
            .is_none(),
        "{got}"
    );
    assert!(
        defaults.get("accounts[2].analytics.user.t1").is_none(),
        "{defaults}"
    );
}

/// A database with «Проєкт» (`user.t1`, may be a cost object) and «Напрям» (`user.t2`), and the
/// objects «Альфа» (`user.t1`) and «Мобільні» (`user.t2`); returns the org and the two ids.
fn project_and_direction(
    t: &mut TestApp,
    org_name: &str,
) -> (Id, serde_json::Value, serde_json::Value) {
    let org = t.org(org_name);
    for (name, cost_object) in [("Проєкт", true), ("Напрям", false)] {
        t.ok(
            "catalog.save",
            json!({"type": "analytic_type", "item": {"name": name, "data": {
                "nameOne": name, "nameMany": name, "values": "OWN_LIST",
                "mayBeCostObject": cost_object}}}),
        );
    }
    let mut object = |name: &str, subtype: &str| {
        t.ok(
            "catalog.save",
            json!({"type": "analytic_object", "item": {"name": name, "subtype": subtype,
                "data": {"org": org}}}),
        )["id"]
            .clone()
    };
    let alpha = object("Альфа", "user.t1");
    let mobile = object("Мобільні", "user.t2");
    (org, alpha, mobile)
}

/// The per-side blocks of a manual operation take the defaults like any other block, each on the
/// account of its side: the debit 23 takes «Альфа» by the rule, while the credit 631 and the debit
/// 92 take nothing (the rule does not allow «Проєкт» there).
#[test]
fn a_manual_operation_takes_the_defaults_on_the_accounts_the_rules_allow() {
    let mut t = TestApp::new();
    let (org, alpha, _) = project_and_direction(&mut t, "ТОВ «Ручна»");
    t.ok(
        "analytics.rule.set",
        json!({"org": org, "validFrom": "2026-01-01", "rules": [{"analyticType": "user.t1",
            "enabled": true, "accounts": [{"mask": "23", "presence": "ALLOWED"}],
            "defaultValue": alpha}]}),
    );
    let mut doc = t.doc_json(
        "manual_operation",
        org,
        "2026-03-10",
        json!({}),
        json!({"entries": [
            {"dr": "23", "cr": "631", "amount": "100"},
            {"dr": "92", "cr": "631", "amount": "50"},
            {"cr": "631", "amount": "10"},
        ]}),
    );
    doc["comment"] = json!("Витрати");
    let saved = t.save_doc(doc, false);
    let got = t.ok("doc.get", json!({"id": saved["id"]}));
    let rows = &got["tables"]["entries"];
    assert_eq!(rows[0]["drAnalytics"]["user.t1"], alpha, "{got}");
    for (i, block) in [
        (0, "crAnalytics"),
        (1, "drAnalytics"),
        (1, "crAnalytics"),
        (2, "drAnalytics"),
    ] {
        assert!(
            rows[i][block].get("user.t1").is_none(),
            "entries[{i}].{block}: {got}"
        );
    }
    let defaults = &got["analyticsDefaults"];
    assert_eq!(
        defaults["entries[0].drAnalytics.user.t1"],
        json!({"source": "RULE", "label": "за правилом організації"}),
        "{defaults}"
    );
    assert_eq!(defaults.as_object().map(|m| m.len()), Some(1), "{defaults}");
}

/// The value derived from the cost object of a block is named in `analyticsDefaults` by its
/// object; the value of the cost object itself is the accountant's.
#[test]
fn the_answer_names_the_value_derived_from_the_cost_object() {
    let mut t = TestApp::new();
    let (org, alpha, mobile) = project_and_direction(&mut t, "ТОВ «Похідна»");
    t.ok(
        "analytics.rule.set",
        json!({"org": org, "validFrom": "2026-01-01", "rules": [
            {"analyticType": "user.t1", "enabled": true,
                "accounts": [{"mask": "23", "presence": "ALLOWED"}]},
            {"analyticType": "user.t2", "enabled": true,
                "accounts": [{"mask": "23", "presence": "ALLOWED"}],
                "derivedFromCostObject": true},
        ]}),
    );
    t.ok(
        "analytics.derived.set",
        json!({"org": org, "validFrom": "2026-01-01", "sourceItem": alpha,
            "analyticType": "user.t2", "value": mobile}),
    );
    let mut doc = t.doc_json(
        "manual_operation",
        org,
        "2026-03-10",
        json!({}),
        json!({"entries": [{"dr": "23", "cr": "631", "amount": "100",
            "drAnalytics": {"user.t1": alpha}}]}),
    );
    doc["comment"] = json!("Витрати проєкту");
    let saved = t.save_doc(doc, false);
    let got = t.ok("doc.get", json!({"id": saved["id"]}));
    assert_eq!(
        got["tables"]["entries"][0]["drAnalytics"],
        json!({"user.t1": alpha, "user.t2": mobile}),
        "{got}"
    );
    assert_eq!(
        got["analyticsDefaults"],
        json!({"entries[0].drAnalytics.user.t2":
            {"source": "COST_OBJECT", "label": "з об'єкта витрат «Альфа»"}}),
        "{got}"
    );
}

/// A document with a header block and a contract: the rule takes «Проєкт» from the field «Договір»,
/// that is, the value of the type in the block «Аналітика» of the contract's card.
fn with_contract() -> FnDocument {
    let meta = DocumentTypeMeta::new("test_default_field", "Тест", "Тести", "test")
        .field(FieldMeta::reference("contract", "Договір", "test_contract"))
        .field(FieldMeta::new(
            "analytics",
            "Аналітика",
            FieldKind::Analytics,
        ));
    FnDocument::new(meta, |_, _| Ok(MovementSet::new()))
}

#[test]
fn the_rule_takes_the_value_from_the_card_of_a_field() {
    let mut t =
        TestApp::builder()
            .configure(|m| {
                m.catalog(
                    CatalogTypeMeta::of("test_contract", "Договір", "Договори").field(
                        FieldMeta::new("analytics", "Аналітика", FieldKind::Analytics),
                    ),
                );
                m.document(with_contract());
            })
            .build();
    let (org, alpha, _) = project_and_direction(&mut t, "ТОВ «Договірна»");
    t.ok(
        "analytics.rule.set",
        json!({"org": org, "validFrom": "2026-01-01", "rules": [{"analyticType": "user.t1",
            "enabled": true, "accounts": [{"mask": "23", "presence": "ALLOWED"}],
            "defaultField": "contract"}]}),
    );
    let contract = t.ok(
        "catalog.save",
        json!({"type": "test_contract", "item": {"name": "Договір № 12/26",
            "data": {"analytics": {"user.t1": alpha}}}}),
    )["id"]
        .clone();
    let doc = t.doc_json(
        "test_default_field",
        org,
        "2026-03-10",
        json!({"contract": contract}),
        json!({}),
    );
    let saved = t.save_doc(doc, false);
    let got = t.ok("doc.get", json!({"id": saved["id"]}));
    assert_eq!(got["header"]["analytics"]["user.t1"], alpha, "{got}");
    assert_eq!(
        got["analyticsDefaults"],
        json!({"analytics.user.t1": {"source": "FIELD", "label": "з поля «Договір»"}}),
        "{got}"
    );
}

/// With the analytics on, an entry of a document costs no more statements than with it off: the
/// type of the document is read once per transaction (the pipeline knows it), and the rules once
/// per organization and date, not once per entry.
#[test]
fn an_entry_costs_the_same_statements_with_the_analytics_on() {
    let mut t = TestApp::new();
    let (on, _, _) = project_and_direction(&mut t, "ТОВ «Увімкнено»");
    t.ok(
        "analytics.rule.set",
        json!({"org": on, "validFrom": "2026-01-01", "rules": [{"analyticType": "user.t1",
            "enabled": true, "accounts": [{"mask": "92", "presence": "ALLOWED"}]}]}),
    );
    let off = t.org("ТОВ «Вимкнено»");
    fn statements(t: &mut TestApp, org: Id, n: usize) -> Vec<String> {
        let rows = vec![("92", "631", "10"); n];
        let counter = store::perf::count_texts_on(&mut t.conn).unwrap();
        t.manual(org, "2026-03-10", &rows);
        let (counted, texts) = counter.finish_with_texts(&mut t.conn).unwrap();
        assert_eq!(counted.statements, texts.len() as u64);
        texts
    }
    /// How many times each statement ran for the 6 entries more.
    fn per_entry(t: &mut TestApp, org: Id) -> BTreeMap<String, i64> {
        let mut times = BTreeMap::new();
        for sql in statements(t, org, 1) {
            *times.entry(sql).or_insert(0) -= 1;
        }
        for sql in statements(t, org, 7) {
            *times.entry(sql).or_insert(0) += 1;
        }
        times
    }
    // A first posting of each organization warms what is read once.
    statements(&mut t, on, 1);
    statements(&mut t, off, 1);
    let with = per_entry(&mut t, on);
    let without = per_entry(&mut t, off);
    let total = |times: &BTreeMap<String, i64>| times.values().sum::<i64>();
    // The statements by name: this count differed once (204 against 202) and the
    // numbers alone did not tell which ones.
    let differ: Vec<String> = with
        .keys()
        .chain(without.keys())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .filter_map(|sql| {
            let of = |times: &BTreeMap<String, i64>| times.get(sql).copied().unwrap_or(0);
            (of(&with) != of(&without))
                .then(|| format!("{} on, {} off: {sql}", of(&with), of(&without)))
        })
        .collect();
    assert_eq!(
        total(&with),
        total(&without),
        "6 entries more: {} statements on, {} off\n{}",
        total(&with),
        total(&without),
        differ.join("\n")
    );
}

/// A document of one entry, Дт 23 Кт 631, whose debit gets the expense item and the division by
/// kind (the slots 1 and 2 of 23); with `move_to_92` the posting then moves the debit to 92. The
/// header has a block «Аналітика», so the core places its values too.
fn two_slots() -> FnDocument {
    let meta = DocumentTypeMeta::new("test_resolve_slots", "Тест", "Тести", "test")
        .writes_entries()
        .field(FieldMeta::reference("fees", "Стаття", "expense_item").required())
        .field(FieldMeta::reference("division", "Підрозділ", "division").required())
        .field(FieldMeta::boolean("move_to_92", "На 92"))
        .field(FieldMeta::new(
            "analytics",
            "Аналітика",
            FieldKind::Analytics,
        ));
    FnDocument::new(meta, |ctx, doc| {
        let chart = ctx.chart()?;
        let fees = doc.header.req_id("fees", "Стаття")?;
        let division = doc.header.req_id("division", "Підрозділ")?;
        let mut e = GlEntry::new("23", "631", Amount::from_int(100))
            .dr_by_kind(&chart, [("expense_item", fees), ("division", division)]);
        if doc.header.get("move_to_92") == Some(&json!(true)) {
            e.dr = engine::acc::ADMINISTRATIVE_EXPENSES.account();
        }
        let read = format!("{:?}", e.dr_sub);
        let mut set = MovementSet::new();
        set.entry(e.content(read));
        Ok(set)
    })
}

/// Every slot a value by kind belongs to is filled when the value is given, not only the first one:
/// a mutation «only the slot 0» leaves the tests above green.
#[test]
fn every_slot_of_the_kinds_is_filled_when_given() {
    let mut t = TestApp::builder()
        .configure(|m| {
            m.document(two_slots());
        })
        .build();
    let org = t.org("ТОВ «Слоти»");
    let fees = t.by_code("expense_item", "bank_fees");
    let division = t.ok(
        "catalog.save",
        json!({"type": "division", "item": {"name": "Цех", "data": {"org": org}}}),
    )["id"]
        .clone();
    let id = t.post_doc(
        "test_resolve_slots",
        org,
        "2026-03-10",
        json!({"fees": fees, "division": division}),
        json!({}),
    );
    let entries = t.entries(id);
    assert_eq!(entries.len(), 1);
    let e = &entries[0].entry;
    assert_eq!(e.dr_sub[0], Some(fees.to_string()), "{:?}", e.dr_sub);
    assert_eq!(e.dr_sub[1].as_deref(), division.as_str(), "{:?}", e.dr_sub);
    assert_eq!(e.content, format!("{:?}", e.dr_sub));
}

/// Changing an account after its values by kind were placed is rejected at the write, also when the
/// document has a block «Аналітика» whose values the core places again (the second placing would
/// take the new account as the one of the slots).
#[test]
fn an_account_changed_after_the_values_by_kind_is_refused_with_a_block() {
    let mut t = TestApp::builder()
        .configure(|m| {
            m.document(two_slots());
        })
        .build();
    let org = t.org("ТОВ «Слоти»");
    let fees = t.by_code("expense_item", "bank_fees");
    let division = t.ok(
        "catalog.save",
        json!({"type": "division", "item": {"name": "Цех", "data": {"org": org}}}),
    )["id"]
        .clone();
    let doc = t.doc_json(
        "test_resolve_slots",
        org,
        "2026-03-10",
        json!({"fees": fees, "division": division, "move_to_92": true}),
        json!({}),
    );
    let err = t.err("doc.save", json!({"doc": doc, "post": true}));
    assert!(
        err.message.contains("рахунок задають до значень за видом"),
        "{err:?}"
    );
}
