//! Reading the analytics R: one expression, `Expr::Analytic`, reads a type both in a subconto slot
//! of an account and in the set of dimensions of a side; `ledger.query.run` gives the rows of the
//! same plan; the member `BY_ANALYTICS` of the GL totals keeps the sides that have a set and leaves
//! the others out.

use std::time::{Duration, Instant};

use engine::platform::analytics::AnalyticTypeCode;
use engine::platform::ledger::query::{
    Agg, Cond, Expr, KeyVal, Limits, Op, Param, QueryPlan, Relation, SideSel,
};
use engine::testing::TestApp;
use kernel::Id;
use serde_json::json;

/// A statement of raw SQL past the write API (the sides the documents of R will write).
fn raw(t: &TestApp, sql: &str, params: impl rusqlite::Params) {
    engine::testing::unguarded(|| t.conn.execute(sql, params)).unwrap();
}

/// A database with the organization's Дт 23 Кт 631 100,00 (the division in the slot of 23) and Дт
/// 92 Кт 631 200,00 (the division in the set of the debit); the derived data are rebuilt as after
/// an upgrade.
fn base() -> (TestApp, Id, Id) {
    let mut t = TestApp::new();
    let org = t.org("ТОВ «Аналітика»");
    t.manual(
        org,
        "2026-01-15",
        &[("23", "631", "100"), ("92", "631", "200")],
    );
    // A value of a set is a catalog item (`led_core_dim_set_items.value` refers to it), so an item
    // in the database stands for the division, as in the tests of the format.
    let division = org;
    let chart = t.read(|ctx| ctx.chart());
    let slot = chart
        .get("23")
        .and_then(|a| a.subconto_index("division"))
        .expect("23 keeps the division in a slot");
    assert!(
        chart
            .get("92")
            .is_some_and(|a| a.subconto_index("division").is_none()),
        "92 has no slot of the division: a set carries it"
    );
    raw(
        &t,
        &format!(
            "UPDATE led_core_gl_entries SET dr_sub{} = ?1 WHERE dr_account = '23'",
            slot + 1
        ),
        [division],
    );
    let key = engine::testing::store_dim_set(&t.conn, &[("division", division)])
        .unwrap()
        .unwrap();
    raw(
        &t,
        "UPDATE led_core_gl_entries SET dr_dims = ?1 WHERE dr_account = '92'",
        [&key],
    );
    engine::platform::storage::tiers::rebuild_all(&t.app, &mut t.conn).unwrap();
    (t, org, division)
}

fn limits() -> Limits {
    Limits {
        deadline: Instant::now() + Duration::from_secs(10),
        max_rows: 100,
    }
}

/// «Підрозділ» on 23 (a slot) and on 92 (a set): the same expression gives the same value.
#[test]
fn the_division_of_a_slot_and_of_a_set_is_one_expression() {
    let (t, org, division) = base();
    let plan = QueryPlan {
        keys: vec![
            Expr::Col("acc"),
            Expr::Analytic {
                side: SideSel::Own,
                code: AnalyticTypeCode::parse("division").unwrap(),
            },
        ],
        aggs: vec![Agg::Sum("dr")],
        ..QueryPlan::new(Relation::Sides {
            branch: vec![Cond::Cmp {
                expr: Expr::Col("org_id"),
                op: Op::Eq,
                value: Param::Text(org.to_string()),
            }],
        })
    };
    let rows = t.read(|ctx| Ok(ctx.query(&plan, limits()).unwrap()));
    let of = |acc: &str| {
        rows.iter()
            .find(|r| r.keys[0] == KeyVal::Text(acc.into()))
            .map(|r| (r.keys[1].clone(), r.vals[0]))
    };
    let div = KeyVal::Text(division.to_string());
    assert_eq!(of("23"), Some((div.clone(), 10_000)), "{rows:?}");
    assert_eq!(of("92"), Some((div, 20_000)), "{rows:?}");
    // The other side of both entries has no division.
    assert_eq!(of("631").map(|r| r.0), Some(KeyVal::Null), "{rows:?}");

    // The public contract gives the same rows by the code of the type, with the value and its name.
    let mut t = t;
    let r = t.ok(
        "ledger.query.run",
        json!({
            "relation": "SIDES", "org": org, "from": "2026-01-01", "to": "2026-01-31",
            "filter": [{"col": "acc", "op": "IN", "values": ["23", "92"]}],
            "groupBy": [{"col": "acc"}, {"analytic": "division"}],
            "measures": [{"sum": "dr"}],
        }),
    );
    assert_eq!(r["columns"], json!(["acc", "division", "dr"]), "{r}");
    let rows = r["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 2, "{r}");
    for row in rows {
        assert_eq!(row[1]["id"], json!(division.to_string()), "{r}");
    }
    let total: f64 = rows
        .iter()
        .map(|row| {
            row[2]
                .as_str()
                .map_or_else(|| row[2].as_f64().unwrap(), |s| s.parse().unwrap())
        })
        .sum();
    assert!((total - 300.0).abs() < 1e-9, "{r}");
    // A set is not a column of the model, so neither the plan nor the contract reaches it.
    let e = t.err(
        "ledger.query.run",
        json!({
            "relation": "ENTRIES", "org": org, "from": "2026-01-01", "to": "2026-01-31",
            "groupBy": [{"col": "dr_dims"}], "measures": [{"count": true}],
        }),
    );
    assert_eq!(e.code, 1001, "{e:?}");
}

/// The member `BY_ANALYTICS` includes the side of 92 with a set, but not the plain sides; the
/// reader by cost object gives the set's side under «no cost object».
#[test]
fn the_fold_by_analytics_keeps_the_sides_of_a_set() {
    let (t, org, _) = base();
    let figures = t.read(|ctx| {
        ctx.cost_object_figures(
            &org,
            &["23".to_string(), "92".to_string(), "631".to_string()],
            "2026-01-01".parse().unwrap(),
            "2026-01-31".parse().unwrap(),
        )
    });
    assert_eq!(figures.len(), 1, "{figures:?}");
    let f = figures[&("92".to_string(), None)];
    assert_eq!((f.turn_dr, f.turn_cr, f.alloc_dr), (20_000, 0, 0));
}
