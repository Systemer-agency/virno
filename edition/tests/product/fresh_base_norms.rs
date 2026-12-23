//! «Самодостатній реліз»: the norms are in the binary. A database created by `ledgerd` itself (in
//! an empty directory, with no norm file next to it and nothing from the network) computes the
//! payroll, VAT, ЄСВ and the limits of a ФОП today and on 1 January of next year, so it shows
//! whether the release has the norms of the new year.
//!
//! The dates come from the real clock: a release that lacks a norm of the new year turns this test
//! red on the first day of the year.

use crate::build_app;
use chrono::{Datelike, NaiveDate};
use serde_json::{Value, json};
use server::open_db;

/// The norms that every monthly calculation reads.
const KEY_NORMS: &[&str] = &[
    "min_wage",
    "subsistence_min_able",
    "payroll.psp_amount",
    "payroll.psp_income_limit",
    "pdfo_rate",
    "military_levy_rate",
    "esv_rate",
    "esv_max_base_mult",
    "vat_rates",
    "fop.limit_mult_g1",
    "fop.limit_mult_g2",
    "fop.limit_mult_g3",
];

fn call(app: &engine::App, conn: &mut rusqlite::Connection, method: &str, params: Value) -> Value {
    server::call_once(app, conn, method, params).unwrap_or_else(|e| panic!("{method}: {e:?}"))
}

#[test]
fn a_base_of_the_binary_computes_with_its_built_in_norms_today_and_next_year() {
    // An empty directory: the binary has nothing next to it except the database it creates.
    let dir = tempfile::Builder::new()
        .prefix("oblik-fresh-norms-")
        .tempdir()
        .expect("a temporary directory");
    let db = dir.path().join("fresh.db");
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_ledgerd"))
        .args(["init", "--db"])
        .arg(&db)
        .current_dir(dir.path())
        .env("HOME", dir.path())
        .env("RUST_LOG", "warn")
        .output()
        .expect("ledgerd runs");
    assert!(
        out.status.success(),
        "{} {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let db_text = db.display().to_string();
    let app = build_app(Some(&db_text)).expect("app");
    let mut conn = open_db(&app, &db).expect("the base");
    // The layer of the program: every version built into the binary.
    let builtin: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM pri_core_norm_versions WHERE origin = 'BUILTIN'",
            [],
            |r| r.get(0),
        )
        .expect("count");
    assert_eq!(
        usize::try_from(builtin).expect("count"),
        app.builtin_norm_versions().len()
    );

    let today = chrono::Local::now().date_naive();
    let next_year = NaiveDate::from_ymd_opt(today.year() + 1, 1, 1).expect("1 January");
    for date in [today, next_year] {
        for code in KEY_NORMS {
            let v = call(
                &app,
                &mut conn,
                "norms.effective.get",
                json!({"code": code, "date": date.to_string()}),
            );
            assert_eq!(
                v["state"], "IN_FORCE",
                "норма «{code}» на {date}: {v} — у релізі немає її версії"
            );
        }
    }

    // A company with an employee, a payer of VAT.
    let org = call(
        &app,
        &mut conn,
        "catalog.save",
        json!({"type": "organization", "item": {"name": "ТОВ «Свіжа база»",
               "data": {"edrpou": "41000007", "ipn": "410000070001", "vatPayer": true,
                        "accountingStartDate": format!("{}-01-01", today.year() - 1)}}}),
    )["id"]
        .clone();
    call(
        &app,
        &mut conn,
        "catalog.save",
        json!({"type": "employee", "item": {"name": "Гречко Остап Петрович",
               "data": {"org": org, "rnokpp": "3000009414", "salary": 20000,
                        "expense": {"account": "92"},
                        "hireDate": format!("{}-01-01", today.year() - 1)}}}),
    );
    for date in [today, next_year] {
        let period = format!("{}-{:02}", date.year(), date.month());
        // The month's payroll: the salary, ПДФО, military levy and ЄСВ.
        let doc = call(
            &app,
            &mut conn,
            "payroll.preview",
            json!({"org": org, "period": period}),
        );
        let text = doc.to_string();
        assert!(text.contains("20000"), "зарплата за {period}: {text}");
        // The year's income limits of a ФОП of groups 1–3: a multiple of the minimum wage on 1
        // January (п. 291.4 ПКУ).
        let jan1 = NaiveDate::from_ymd_opt(date.year(), 1, 1).expect("1 January");
        let mut number = |code: &str| -> f64 {
            let v = call(
                &app,
                &mut conn,
                "norms.effective.get",
                json!({"code": code, "date": jan1.to_string()}),
            );
            v["value"]
                .as_str()
                .and_then(|s| s.parse::<f64>().ok())
                .unwrap_or_else(|| panic!("норма «{code}» на {jan1}: {v}"))
        };
        let min_wage = number("min_wage");
        for group in [
            "fop.limit_mult_g1",
            "fop.limit_mult_g2",
            "fop.limit_mult_g3",
        ] {
            let limit = min_wage * number(group);
            assert!(limit > 0.0, "ліміт ФОП ({group}) на {jan1}: {limit}");
        }
        // The month's tax invoice registration deadlines (VAT).
        let deadlines = call(
            &app,
            &mut conn,
            "vat.deadline.list",
            json!({"org": org, "from": date.to_string(), "to": date.to_string()}),
        );
        assert!(deadlines.is_object() || deadlines.is_array(), "{deadlines}");
    }
}
