//! The chart of accounts of an existing database against the program's chart (`engine.chart_sync`,
//! `engine.chart_matches_program`).
//!
//! An accounting scenario starts from a new database of the current version and cannot hold one
//! from an earlier version, so these tests build «a database seeded by an earlier version» as the
//! other upgrade tests do (`module_facilities.rs`): they write the attributes of the earlier
//! reference chart straight into SQLite and remove the seeder from `sys_core_seeders`, then open
//! the database again (`App::init`).

use engine::accounts::ChartPatch;
use engine::testing::{TestApp, unguarded};
use serde_json::{Value, json};

/// The key of the revised seeder in `sys_core_seeders` for the application of `t`.
fn sync_key(t: &TestApp) -> String {
    format!(
        "{}@{}",
        engine::accounting::chart::CHART_SYNC,
        engine::accounting::chart::reference_revision(&t.app)
    )
}

/// Makes the database of `t` look seeded by the version from before 531 became a currency account
/// and before 308 / 309 appeared (order № 10 of 10.01.2024): 531 lacks the currency flag, there is
/// no 308, and the chart sync never ran.
fn as_an_earlier_base(t: &mut TestApp, extra_sql: &str) {
    let sql = format!(
        "UPDATE pri_core_accounts SET currency = 0 WHERE code = '531';
         DELETE FROM pri_core_accounts WHERE code = '308';
         DELETE FROM sys_core_seeders WHERE name LIKE 'engine.chart_sync@%';
         {extra_sql}"
    );
    t.write(|ctx| {
        unguarded(|| ctx.test_conn().execute_batch(&sql))?;
        // The next release has another revision, so the database is not current for it.
        engine::platform::base_meta::forget_revision(ctx.test_conn())?;
        Ok(())
    });
}

fn reopen(t: &mut TestApp) {
    let app = t.app.clone();
    assert!(!app.is_current(&t.conn).unwrap(), "the sync is pending");
    app.init(&mut t.conn).unwrap();
    assert!(
        app.is_current(&t.conn).unwrap(),
        "the base is current again"
    );
}

fn account(t: &TestApp, code: &str) -> Option<engine::accounts::Account> {
    t.read(|ctx| ctx.account(code))
}

/// The findings of `engine.chart_matches_program` in `integrity.start`.
fn findings(t: &mut TestApp) -> Vec<Value> {
    let r = t.ok("integrity.start", json!({}));
    r["findings"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|f| {
            f["code"] == engine::accounting::chart::CHART_MATCHES_PROGRAM
                || f["rule"] == engine::accounting::chart::CHART_MATCHES_PROGRAM
        })
        .collect()
}

/// The records of the journal about accounts: `(action, entity_id, label, details, op title,
/// op author)`.
fn account_records(t: &TestApp) -> Vec<(String, String, String, Value, String, String)> {
    t.read(|ctx| {
        let mut stmt = ctx.test_conn().prepare(
            "SELECT l.action, l.entity_id, l.label, l.details, o.title, o.user_name
               FROM pri_core_audit_entries l JOIN pri_core_audit_operations o ON o.id = l.op_id
              WHERE l.entity = 'ACCOUNT' ORDER BY l.id",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                serde_json::from_str::<Value>(&r.get::<_, String>(3)?).unwrap_or(Value::Null),
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
            ))
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    })
}

#[test]
fn a_new_base_has_the_chart_of_the_program_and_nothing_to_sync() {
    let mut t = TestApp::new();
    t.org("ТОВ «Нова база»");
    // The sync ran in the new database (its key is applied) and changed nothing.
    let key = sync_key(&t);
    let applied: bool = t.read(|ctx| {
        Ok(ctx.test_conn().query_row(
            "SELECT EXISTS(SELECT 1 FROM sys_core_seeders WHERE name = ?1)",
            [&key],
            |r| r.get(0),
        )?)
    });
    assert!(applied, "{key}");
    assert!(account_records(&t).is_empty());
    assert!(account(&t, "531").unwrap().currency);
    assert!(findings(&mut t).is_empty());
}

#[test]
fn an_earlier_base_gets_the_attributes_of_an_account_without_entries() {
    let mut t = TestApp::new();
    t.org("ТОВ «Лізинг»");
    as_an_earlier_base(&mut t, "");
    assert!(!account(&t, "531").unwrap().currency);
    // Before the opening the rule shows what differs.
    let before = findings(&mut t);
    assert_eq!(before.len(), 2, "{before:#?}");
    reopen(&mut t);
    let a = account(&t, "531").unwrap();
    assert!(a.currency, "531 is a currency account now");
    assert_eq!(a.name, "Зобов'язання з фінансової оренди");
    assert_eq!(a.subconto, vec!["counterparty", "contract"]);
    let added = account(&t, "308").expect("308 added");
    assert_eq!(added.parent_code.as_deref(), Some("30"));
    let records = account_records(&t);
    assert_eq!(records.len(), 2, "{records:#?}");
    let (action, code, label, details, title, author) = &records
        .iter()
        .find(|r| r.1 == "531")
        .cloned()
        .expect("the record of 531");
    assert_eq!(action, "CHART_SYNC");
    assert_eq!(code, "531");
    assert_eq!(label, "Рахунок 531 «Зобов'язання з фінансової оренди»");
    assert_eq!(title, "Оновлено дані бази");
    assert_eq!(author, "Система");
    assert_eq!(details["before"]["currency"], false);
    assert_eq!(details["after"]["currency"], true);
    let reason = details["reason"].as_str().unwrap();
    assert!(
        reason.starts_with(&format!(
            "Ознаки рахунку оновлено до плану рахунків програми версії {}",
            t.app.version()
        )),
        "{reason}"
    );
    assert_eq!(
        details["changes"],
        json!(["валютний облік: у базі — ні, у плані рахунків програми — так"])
    );
    let add = records.iter().find(|r| r.1 == "308").unwrap();
    assert_eq!(add.0, "CHART_ADD");
    // The journal names the action.
    assert_eq!(
        engine::audit::kinds::action_label("ACCOUNT", "CHART_SYNC"),
        "Ознаки рахунку оновлено до плану рахунків програми"
    );
    assert!(findings(&mut t).is_empty());
    // Opening it once more changes nothing.
    let app = t.app.clone();
    app.init(&mut t.conn).unwrap();
    assert_eq!(account_records(&t).len(), 2);
}

#[test]
fn an_account_with_entries_keeps_its_attributes_and_is_reported() {
    let mut t = TestApp::new();
    let org = t.org("ТОВ «Лізинг»");
    // An earlier database where the lease is already recorded on 531 in hryvnias.
    t.write(|ctx| {
        unguarded(|| {
            ctx.test_conn().execute(
                "UPDATE pri_core_accounts SET currency = 0 WHERE code = '531'",
                [],
            )
        })?;
        Ok(())
    });
    t.manual(org, "2026-03-10", &[("92", "531", "120000")]);
    as_an_earlier_base(&mut t, "");
    reopen(&mut t);
    // The entries keep their meaning: 531 stays without the currency
    // (engine.chart_attributes_frozen).
    assert!(!account(&t, "531").unwrap().currency);
    // 308 is added anyway (30 has no entries).
    assert!(account(&t, "308").is_some());
    assert!(account_records(&t).iter().all(|r| r.1 != "531"));
    let found = findings(&mut t);
    assert_eq!(found.len(), 1, "{found:#?}");
    let f = &found[0];
    let all = f.to_string();
    assert!(
        all.contains("Рахунок 531 «Зобов'язання з фінансової оренди»: ознаки відрізняються від плану рахунків програми — валютний облік: у базі — ні, у плані рахунків програми — так; рахунок має проводки, тому програма його не змінює"),
        "{f:#}"
    );
    assert!(
        all.contains("зобов'язання й вимоги за договорами в іноземній валюті не переоцінюються на дату балансу"),
        "{f:#}"
    );
    assert!(
        all.contains("створіть нову базу (екран входу → «Керування базами…» → «Створити базу…»)"),
        "{f:#}"
    );
    assert_eq!(f["outcome"], "WARN", "{f:#}");
}

#[test]
fn an_account_of_the_user_with_a_code_of_the_chart_is_not_rewritten() {
    let mut t = TestApp::new();
    t.org("ТОВ «Свій рахунок»");
    // A sub-account the user created before the program claimed its code keeps its own name and
    // attributes.
    as_an_earlier_base(
        &mut t,
        "UPDATE pri_core_accounts SET name = 'Лізинг за нашим договором' WHERE code = '531';",
    );
    reopen(&mut t);
    let a = account(&t, "531").unwrap();
    assert!(!a.currency);
    assert_eq!(a.name, "Лізинг за нашим договором");
    let found = findings(&mut t);
    assert_eq!(found.len(), 1, "{found:#?}");
    assert!(
        found[0]
            .to_string()
            .contains("рахунок створено в базі (у плані рахунків програми рахунок 531 називається «Зобов'язання з фінансової оренди»), тому програма його не змінює"),
        "{:#}",
        found[0]
    );
}

#[test]
fn a_correction_of_the_reference_chart_in_a_newer_version_reaches_an_existing_base() {
    // A database of the current version.
    let mut t = TestApp::new();
    let org = t.org("ТОВ «Оновлення»");
    t.manual(org, "2026-03-10", &[("92", "685", "500")]);
    // A newer version whose reference chart keeps one more account and 685 by division (a module's
    // patch). Its revision differs, so the database is not current and its next opening brings it
    // up to date.
    let newer = TestApp::builder()
        .configure(|m| {
            m.contribute::<engine::app::ChartPatches>(ChartPatch::add_subconto("93", "division"));
            m.contribute::<engine::app::ChartPatches>(ChartPatch::add_subconto("685", "division"));
        })
        .build();
    assert_ne!(
        engine::accounting::chart::reference_revision(&newer.app),
        engine::accounting::chart::reference_revision(&t.app)
    );
    let app = newer.app.clone();
    assert!(!app.is_current(&t.conn).unwrap());
    app.init(&mut t.conn).unwrap();
    assert!(app.is_current(&t.conn).unwrap());
    // 93 had no entries: updated; 685 has entries: kept
    assert!(
        account(&t, "93")
            .unwrap()
            .subconto
            .ends_with(&["division".to_string()])
    );
    assert!(
        !account(&t, "685")
            .unwrap()
            .subconto
            .contains(&"division".to_string())
    );
}

/// The findings of `engine.settlements_party_account` in `integrity.start`.
fn party_findings(t: &mut TestApp) -> Vec<Value> {
    let r = t.ok("integrity.start", json!({}));
    r["findings"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|f| f["rule"] == "engine.settlements_party_account")
        .collect()
}

/// A domestic buyer's currency debt that the documents of an earlier release left on 362. In a
/// database of this version 361 keeps the currency, and the warning names the transfer with the
/// currency amount. In a database created earlier whose 361 has entries, 361 stays a hryvnia
/// account (`engine.chart_attributes_frozen`): the write API rejects a currency amount on it, so
/// the warning names a new database, not a transfer that cannot be posted.
#[test]
fn a_currency_tail_of_a_domestic_buyer_names_the_new_base_when_361_keeps_no_currency() {
    let mut t = TestApp::new();
    let org = t.org("ТОВ «Стара база»");
    let cp = t.counterparty("ТОВ «Резидент-Покупець»");
    let usd = t.currency("USD");
    let c = t.catalog(
        "contract",
        "Договір у USD № Р-3",
        json!({"org": org, "counterparty": cp, "kind": "SALE", "currency": usd}),
    );
    t.set_rate("USD", "2025-12-31", "41.00");
    // 100 USD × 41,00 = 4 100,00 on 362, as documents under the earlier rule left it.
    let doc = t.doc_json(
        "opening_balance",
        org,
        "2025-12-31",
        json!({}),
        json!({
            "settlements": [{"counterparty": cp, "contract": c, "side": "CUSTOMER",
                             "amount": 4100, "curAmount": 100, "account": "362"}],
            "accounts": [{"account": "401", "cr": 4100}],
        }),
    );
    t.save_doc(doc, true);

    let now = party_findings(&mut t);
    assert_eq!(now.len(), 1, "{now:#?}");
    let message = now[0]["message"].as_str().unwrap();
    assert!(
        message.ends_with("перенесіть Дт 361 Кт 362 4 100,00 грн (100,00 USD)"),
        "{message}"
    );

    // The database of an earlier version: 361 without the currency flag.
    t.write(|ctx| {
        unguarded(|| {
            ctx.test_conn()
                .execute_batch("UPDATE pri_core_accounts SET currency = 0 WHERE code = '361'")
        })?;
        // A change of the chart past its writer raises the version as the frame of a migration does
        // (no trigger): the cache of the chart forgets it.
        engine::platform::base_meta::bump_chart_version(ctx.test_conn())?;
        Ok(())
    });
    let then = party_findings(&mut t);
    assert_eq!(then.len(), 1, "{then:#?}");
    let message = then[0]["message"].as_str().unwrap();
    assert!(
        message.ends_with(
            "у цій базі 361 не веде валютного обліку — валютні розрахунки з ним ведіть у новій базі"
        ),
        "{message}"
    );
    let fix = then[0]["fix"].as_str().unwrap();
    assert!(fix.contains("Створіть нову базу"), "{fix}");
    assert!(!fix.contains("Перенесіть сальдо"), "{fix}");
}

/// Account analytics that cannot be read (a damaged database) are an error of the chart of
/// accounts, never an account without analytics: its entries would be posted without their parties.
#[test]
fn an_account_whose_analytics_do_not_read_is_an_error_of_the_chart() {
    let mut t = TestApp::new();
    t.write(|ctx| {
        unguarded(|| {
            ctx.test_conn().execute_batch(
                "UPDATE pri_core_accounts SET subconto = '[' WHERE code = '361';
                 UPDATE sys_core_base_meta SET value = value || 'x' WHERE key = 'chart_version';",
            )
        })?;
        Ok(())
    });
    t.read(|ctx| {
        assert!(ctx.chart().is_err());
        Ok(())
    });
}
