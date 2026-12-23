//! Т2 `BalanceSign` / Т8 `ZeroAfterStep` by every analytics (`By::Analytics`): a closed account is
//! zero for each set of its subconto values, not only in total. The stub document `test_shift`
//! debits 91 «Загальновиробничі витрати» under one division and credits it under another (like a
//! closing that credits a default division while the balance sits on another), so 91 is zero in
//! total but not by division.

use chrono::NaiveDate;
use engine::invariants::{Allowed, BalanceSign, By, Gate, Outcome, SignBreach, SignMoment};
use engine::prelude::*;
use engine::testing::TestFields;
use engine::testing::{FnDocument, TestApp};
use engine::{Area, Basis, CheckCtx, RuleMeta};
use pretty_assertions::assert_eq;

/// Дт 91 [debit] Кт 949 and Дт 949 Кт 91 [credit] for the amount; a blank division means no value.
fn shift() -> FnDocument {
    FnDocument::new(
        DocumentTypeMeta::new("test_shift", "Перенесення", "Перенесення", "test")
            .writes_entries()
            .field(FieldMeta::reference(
                "debit",
                "Дебет: підрозділ",
                "division",
            ))
            .field(FieldMeta::reference(
                "credit",
                "Кредит: підрозділ",
                "division",
            ))
            .field(FieldMeta::amount("amount", "Сума")),
        |ctx, doc| {
            let chart = ctx.chart()?;
            let amount = doc.header.get_amount("amount")?;
            let div = |f: &str| doc.header.get_id(f);
            let mut set = MovementSet::new();
            set.entry(
                GlEntry::new("91", "949", amount).dr_by_kind(&chart, [("division", div("debit")?)]),
            );
            set.entry(
                GlEntry::new("949", "91", amount)
                    .cr_by_kind(&chart, [("division", div("credit")?)]),
            );
            Ok(set)
        },
    )
    .checked()
}

fn end_of_march(_: &CheckCtx<'_>, _: &Id, _: &Area) -> Result<Vec<SignMoment>> {
    Ok(vec![SignMoment {
        date: NaiveDate::from_ymd_opt(2026, 3, 31).unwrap(),
        document: None,
        label: "березень 2026".into(),
    }])
}

fn message(b: &SignBreach<'_>) -> String {
    let key: Vec<String> = b.key.iter().map(|(k, v)| format!("{k}={v}")).collect();
    format!("{} [{}]: {}", b.account, key.join(", "), b.balance)
}

fn warn(m: RuleMeta) -> RuleMeta {
    m.norm(Basis::new("Тестова норма", "п. 1"))
        .gate(Gate::Integrity)
        .outcome(Outcome::Warn)
}

const fn closed(code: &'static str, by: By) -> BalanceSign {
    BalanceSign {
        code,
        label: "Тест: 91 закрито",
        norm: "Тестова норма, п. 1",
        accounts: &["91"],
        allowed: Allowed::Zero,
        by,
        at_most: &[],
        moments: end_of_march,
        message,
        cause: "",
        fix: "",
        link: None,
        meta: warn,
    }
}

const BY_ANALYTICS: BalanceSign = closed("test.closed_by_analytics", By::Analytics);
const BY_GROUP: BalanceSign = closed("test.closed_in_total", By::Group);

fn findings(t: &mut TestApp, org: Id, rule: &str) -> Vec<Value> {
    let r = t.ok("integrity.start", json!({"org": org, "to": "2026-03-31"}));
    let mut out: Vec<Value> = r["findings"]
        .as_array()
        .into_iter()
        .flatten()
        .chain(r["violations"].as_array().into_iter().flatten())
        .filter(|f| f["rule"] == rule || f["code"] == rule)
        .cloned()
        .collect();
    out.sort_by_key(|f| f["message"].as_str().unwrap_or_default().to_string());
    out
}

#[test]
fn a_closed_account_is_zero_in_every_analytics_not_only_in_total() {
    let mut t = TestApp::builder()
        .configure(|m| {
            m.document(shift());
            m.rule(BY_ANALYTICS);
            m.rule(BY_GROUP);
        })
        .build();
    let org = t.org("ТОВ «Тест»");
    t.set_policy(org, "2026-01-01", &AccountingPolicy::default());
    let cut = t.catalog("division", "Розкрій", json!({"org": org}));
    let sew = t.catalog("division", "Пошиття", json!({"org": org}));
    let post = |t: &mut TestApp, header: Value| {
        let doc = t.doc_json("test_shift", org, "2026-03-20", header, json!({}));
        t.save_doc(doc, true);
    };
    // Within one division the account is zero by every key.
    post(&mut t, json!({"debit": cut, "credit": cut, "amount": "50"}));
    assert_eq!(
        findings(&mut t, org, BY_ANALYTICS.code),
        Vec::<Value>::new()
    );
    // Дт 91 [Розкрій] 120 000,00 credited from 91 [Пошиття]: zero in total, ±120 000,00 by
    // division; 300,00 debited without a division and credited from «Розкрій»
    post(
        &mut t,
        json!({"debit": cut, "credit": sew, "amount": "120000"}),
    );
    post(&mut t, json!({"credit": cut, "amount": "300"}));
    assert_eq!(findings(&mut t, org, BY_GROUP.code), Vec::<Value>::new());
    let found = findings(&mut t, org, BY_ANALYTICS.code);
    let messages: Vec<&str> = found
        .iter()
        .map(|f| f["message"].as_str().unwrap())
        .collect();
    // The row without a division is a key of its own, not pooled with the others.
    assert_eq!(
        messages,
        vec![
            "91 [expense_item=, division=]: 300.00",
            "91 [expense_item=, division=Пошиття]: -120000.00",
            "91 [expense_item=, division=Розкрій]: 119700.00",
        ],
        "{found:#?}"
    );
    let key = &found[1]["details"];
    assert_eq!(key["account"], "91", "{key}");
    assert_eq!(key["division"], json!(sew), "{key}");
    assert_eq!(key["expense_item"], "", "{key}");
    assert_eq!(key["date"], "2026-03-31", "{key}");
    // The closing credits each key with its own balance, so it is zero again.
    post(
        &mut t,
        json!({"debit": sew, "credit": cut, "amount": "119700"}),
    );
    post(&mut t, json!({"debit": sew, "amount": "300"}));
    assert_eq!(
        findings(&mut t, org, BY_ANALYTICS.code),
        Vec::<Value>::new()
    );
}

/// Дт `dr` Кт `cr` for the amount, the counterparty on whichever side has it.
fn moved() -> FnDocument {
    FnDocument::new(
        DocumentTypeMeta::new("test_move", "Операція", "Операція", "test")
            .writes_entries()
            .field(FieldMeta::string("dr", "Дебет"))
            .field(FieldMeta::string("cr", "Кредит"))
            .field(FieldMeta::reference(
                "counterparty",
                "Контрагент",
                "counterparty",
            ))
            .field(FieldMeta::amount("amount", "Сума")),
        |ctx, doc| {
            let chart = ctx.chart()?;
            let cp = [("counterparty", doc.header.get_id("counterparty")?)];
            let mut set = MovementSet::new();
            set.entry(
                GlEntry::new(
                    &doc.header.get_str("dr").unwrap(),
                    &doc.header.get_str("cr").unwrap(),
                    doc.header.get_amount("amount")?,
                )
                .dr_by_kind(&chart, cp)
                .cr_by_kind(&chart, cp),
            );
            Ok(set)
        },
    )
    .checked()
}

/// The credit of 376 for a counterparty is at most the combined debit of 373 and 374 for the same
/// counterparty: the bound sums the leaves of its group that share a key.
const WITHIN_BOUND: BalanceSign = BalanceSign {
    label: "Тест: кредит 376 не більший за дебет 373 і 374",
    accounts: &["376"],
    allowed: Allowed::CreditOrZero,
    at_most: &["373", "374"],
    ..closed("test.within_bound_by_analytics", By::Analytics)
};

#[test]
fn the_bound_sums_the_leaves_of_its_group_with_one_key() {
    let mut t = TestApp::builder()
        .configure(|m| {
            m.document(moved());
            m.rule(WITHIN_BOUND);
        })
        .build();
    let org = t.org("ТОВ «Тест»");
    t.set_policy(org, "2026-01-01", &AccountingPolicy::default());
    let k = t.counterparty("ТОВ «Контрагент»");
    let post = |t: &mut TestApp, dr: &str, cr: &str, amount: &str| {
        let header = json!({"dr": dr, "cr": cr, "counterparty": k, "amount": amount});
        let doc = t.doc_json("test_move", org, "2026-03-20", header, json!({}));
        t.save_doc(doc, true);
    };
    // The bound is Дт 373 60,00 + Дт 374 50,00 = 110,00, and Кт 376 100,00 is within it (a bound
    // from one leaf, 60,00 or 50,00, would report it).
    post(&mut t, "373", "949", "60");
    post(&mut t, "374", "949", "50");
    post(&mut t, "949", "376", "100");
    assert_eq!(
        findings(&mut t, org, WITHIN_BOUND.code),
        Vec::<Value>::new()
    );
    // Кт 376 120,00 > 110,00
    post(&mut t, "949", "376", "20");
    let found = findings(&mut t, org, WITHIN_BOUND.code);
    let messages: Vec<&str> = found
        .iter()
        .map(|f| f["message"].as_str().unwrap())
        .collect();
    assert_eq!(
        messages,
        vec!["376 [counterparty=ТОВ «Контрагент»]: -120.00"],
        "{found:#?}"
    );
}
