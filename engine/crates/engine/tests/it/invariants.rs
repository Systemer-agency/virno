//! Property-based invariants of the ledger:
//! * Σ Dt = Σ Ct for opening balances, turnovers and closing balances of the trial balance;
//! * for every trial balance row: closing net = opening net + turnover net;
//! * the trial balance of a period equals the sum of trial balances of its sub-periods
//!   (turnovers) and chains balances (closing of one = opening of the next);
//! * reposting is idempotent (same entries, same trial balance).

use engine::prelude::*;
use engine::testing::TestApp;
use proptest::prelude::*;

/// Leaf accounts of different kinds (A, P, AP, with/without subconto).
const ACCOUNTS: &[&str] = &[
    "311", "301", "283", "361", "631", "641", "643", "644", "702", "92", "93", "401", "441", "685",
];

#[derive(Debug, Clone)]
struct Op {
    day: u32,
    dr: usize,
    cr: usize,
    kopecks: i64,
    cp: Option<usize>,
}

fn op() -> impl Strategy<Value = Op> {
    (
        1u32..=90,
        0..ACCOUNTS.len(),
        0..ACCOUNTS.len(),
        1i64..10_000_000,
        proptest::option::of(0usize..3),
    )
        // The revenue against 44 is a correction of the prior years, refused without its kind
        // (`engine.prior_year_correction_kind`): not an operation of the property.
        .prop_filter("702 against 441", |(_, dr, cr, _, _)| {
            !matches!(
                (ACCOUNTS[*dr], ACCOUNTS[*cr]),
                ("441", "702") | ("702", "441")
            )
        })
        .prop_map(|(day, dr, cr, kopecks, cp)| Op {
            day,
            dr,
            cr,
            kopecks,
            cp,
        })
}

fn date_of(day: u32) -> String {
    // Day 1..=90 → 2026-01-01 ..= 2026-03-31.
    let d = chrono::NaiveDate::from_ymd_opt(2026, 1, 1).unwrap()
        + chrono::Duration::days(i64::from(day) - 1);
    d.format("%Y-%m-%d").to_string()
}

fn setup(ops: &[Op]) -> (TestApp, Id, Vec<Id>) {
    let mut t = TestApp::new();
    let org = t.org("ТОВ «Властивості»");
    let cps: Vec<Id> = (0..3)
        .map(|i| t.counterparty(&format!("Контрагент {i}")))
        .collect();
    // The money accounts move the core's `cash` register, whose balance is controlled, so the test
    // bank account and cash desk start with more than the operations can pay out (25 × 99 999,99);
    // the opening is dated before the checked period.
    t.opening(
        org,
        "2025-12-31",
        &[("311", "10000000", ""), ("301", "10000000", "")],
    );
    let mut docs = Vec::new();
    for o in ops {
        let (dr, cr) = (ACCOUNTS[o.dr], ACCOUNTS[o.cr]);
        let mut entry = json!({"dr": dr, "cr": cr, "amount": Amount::from_scaled(o.kopecks)});
        if let Some(i) = o.cp {
            for (side, acc) in [("drSub1", dr), ("crSub1", cr)] {
                if matches!(acc, "361" | "631" | "643" | "644" | "685") {
                    entry[side] = json!(cps[i]);
                }
            }
        }
        let mut doc = t.doc_json(
            "manual_operation",
            org,
            &date_of(o.day),
            json!({}),
            json!({"entries": [entry]}),
        );
        doc["comment"] = json!("Випадкова операція");
        let v = t.save_doc(doc, true);
        docs.push(Id::parse(v["id"].as_str().unwrap()).unwrap());
    }
    (t, org, docs)
}

fn check_balanced(tb: &ReportResult) -> std::result::Result<(), TestCaseError> {
    prop_assert_eq!(tb.total("openDr"), tb.total("openCr"));
    prop_assert_eq!(tb.total("turnDr"), tb.total("turnCr"));
    prop_assert_eq!(tb.total("closeDr"), tb.total("closeCr"));
    for r in tb.all_rows() {
        // A row of a turnover-only subconto (a cash flow item) has no balance cells.
        if ["openDr", "openCr", "closeDr", "closeCr"]
            .iter()
            .all(|k| !r.cells.contains_key(*k))
        {
            continue;
        }
        let open = r.amount_of("openDr") - r.amount_of("openCr");
        let turn = r.amount_of("turnDr") - r.amount_of("turnCr");
        let close = r.amount_of("closeDr") - r.amount_of("closeCr");
        prop_assert_eq!(close, open + turn, "row {:?}", r.cells);
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 40, ..ProptestConfig::default() })]

    #[test]
    fn trial_balance_is_balanced_and_consistent(ops in prop::collection::vec(op(), 1..25)) {
        let (mut t, org, _) = setup(&ops);
        // Σ Dt = Σ Ct of all entries
        let total: Amount = ops.iter().map(|o| Amount::from_scaled(o.kopecks)).sum();
        let q1 = t.trial_balance(org, "2026-01-01", "2026-03-31");
        prop_assert_eq!(q1.total("turnDr"), total);
        check_balanced(&q1)?;
        let by_sub = t.report("trial_balance", json!({"org": org, "from": "2026-01-01", "to": "2026-03-31", "bySubconto": 2}));
        check_balanced(&by_sub)?;
        prop_assert_eq!(by_sub.totals.clone(), q1.totals.clone());
        // Splitting the quarter: turnovers add up, balances chain.
        let jan = t.trial_balance(org, "2026-01-01", "2026-01-31");
        let feb_mar = t.trial_balance(org, "2026-02-01", "2026-03-31");
        check_balanced(&jan)?;
        check_balanced(&feb_mar)?;
        prop_assert_eq!(jan.total("turnDr") + feb_mar.total("turnDr"), q1.total("turnDr"));
        prop_assert_eq!(jan.total("closeDr"), feb_mar.total("openDr"));
        prop_assert_eq!(jan.total("closeCr"), feb_mar.total("openCr"));
        prop_assert_eq!(feb_mar.total("closeDr"), q1.total("closeDr"));
        // Every account's card ends at the closing balance of the trial balance.
        for acc in ["311", "361", "631", "702"] {
            let card = t.report("account_card", json!({"org": org, "from": "2026-01-01", "to": "2026-03-31", "account": acc}));
            let tb_net = q1.find_row("account", acc).map(|r| r.amount_of("closeDr") - r.amount_of("closeCr")).unwrap_or(Amount::ZERO);
            // The card shows a collapsed balance; the expanded balances of active-passive accounts
            // in the trial balance have the same net.
            let card_net = card.total("closeDr") - card.total("closeCr");
            prop_assert_eq!(card_net, tb_net);
        }
    }

    #[test]
    fn reposting_is_idempotent(ops in prop::collection::vec(op(), 1..15)) {
        let (mut t, org, docs) = setup(&ops);
        let snapshot = |t: &TestApp| -> Vec<(String, String, Amount, String)> {
            let mut all = Vec::new();
            for d in &docs {
                for e in t.entries(*d) {
                    all.push((e.entry.dr.into(), e.entry.cr.into(), e.entry.amount, format!("{:?}{:?}", e.entry.dr_sub, e.entry.cr_sub)));
                }
            }
            all
        };
        let before = snapshot(&t);
        let tb_before = t.trial_balance(org, "2026-01-01", "2026-03-31");
        let r = t.ok("doc.repost", json!({"org": org, "from": "2026-01-01", "to": "2026-03-31"}));
        prop_assert_eq!(r["reposted"].as_u64().unwrap() as usize, docs.len());
        // twice in a row
        t.ok("doc.repost", json!({"org": org, "from": "2026-01-01", "to": "2026-03-31"}));
        prop_assert_eq!(snapshot(&t), before);
        prop_assert_eq!(t.trial_balance(org, "2026-01-01", "2026-03-31"), tb_before);
    }
}
