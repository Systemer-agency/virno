//! A sample of «Акт інвентаризації забезпечення виплат відпусток» for the print samples
//! (`ledgerd print-samples`, the server test `every_print_form_prints_on_the_demo_year`). The demo
//! year keeps no vacation reserve, so the builder turns it on with a new edition of the accounting
//! policy from 01.12 of the demo year (8,3 % of the wage fund) and closes December again; the
//! reserve step then takes the inventory of 31.12 and stores its table. The server runs the builder
//! in a savepoint that it rolls back, so the demo database is never changed.

use std::collections::BTreeMap;

use engine::closing::document::MONTH_CLOSING;
use engine::prelude::*;
use serde::Serialize;

/// The parameters of a month closing call (`closing.month.close`, `…reopen`).
#[derive(Serialize)]
struct OrgPeriod {
    org: String,
    period: String,
}

/// The parameters `{org, …}` of a call for a month.
fn month_params(org: Id, period: String) -> Value {
    serde_json::to_value(OrgPeriod {
        org: org.to_string(),
        period,
    })
    // saturate: print: a missing or unreadable value prints as a blank cell (the document was
    // checked when posted)
    .unwrap_or_default()
}

/// The parameters of `policy.get`.
#[derive(Serialize)]
struct PolicyGet {
    org: String,
    date: String,
}

/// The parameters of `policy.set`.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PolicySet {
    org: String,
    valid_from: String,
    policy: Value,
}

/// The parameters of `closing.month.list`.
#[derive(Serialize)]
struct MonthList {
    org: String,
    year: i32,
}

fn params<T: Serialize>(t: T) -> Value {
    // saturate: print: a missing or unreadable value prints as a blank cell (the document was
    // checked when posted)
    serde_json::to_value(t).unwrap_or_default()
}

/// Builds the sample for `org`: December of `year` closed with the reserve.
pub fn build(ctx: &mut WriteCtx<'_>, org: Id, year: i32) -> Result<BTreeMap<String, Id>> {
    let mut policy = ctx.call_method(
        "policy.get",
        params(PolicyGet {
            org: org.to_string(),
            date: format!("{year}-12-31"),
        }),
    )?;
    if let Value::Object(o) = &mut policy {
        o.remove("validFrom");
        o.remove("org");
        o.remove("warnings");
    }
    policy["payroll"]["vacationReserve"] = json!(true);
    policy["payroll"]["vacationReservePercent"] = json!("8.3");
    policy["engine"]["changeGround"] =
        json!("Забезпечення виплат відпусток (НП(С)БО 11 п. 13) — зразок друкованої форми");
    ctx.call_method(
        "policy.set",
        params(PolicySet {
            org: org.to_string(),
            valid_from: format!("{year}-12-01"),
            policy,
        }),
    )?;
    // The samples of other modules posted on top of the demo year may have changed an earlier
    // closed month, so the closing is redone from that month: reopening the next month unposts the
    // later closings, then the months are closed again in order up to December.
    let months = ctx.call_method(
        "closing.month.list",
        params(MonthList {
            org: org.to_string(),
            year,
        }),
    )?;
    let december = format!("{year}-12");
    let first = months["months"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|m| m["status"] == "NEEDS_RECLOSE")
        // saturate: print: a missing or unreadable value prints as a blank cell (the document was
        // checked when posted)
        .and_then(|m| m["period"].as_str().and_then(|p| p.parse::<Period>().ok()));
    if let Some(first) = first.filter(|p| p.to_string() != december) {
        ctx.call_method(
            "closing.month.reopen",
            month_params(org, first.next().to_string()),
        )?;
        let mut p = first;
        while p.to_string() != december {
            ctx.call_method("closing.month.close", month_params(org, p.to_string()))?;
            p = p.next();
        }
    }
    let closed = ctx.call_method("closing.month.close", month_params(org, december))?;
    let id = closed["docId"]
        .as_str()
        // saturate(own_value): the server's own response (closing.month.close); one without an id
        // is reported just below (ok_or_else)
        .and_then(|s| Id::parse(s).ok())
        .ok_or_else(|| {
            Error::internal(
                "зразок акта інвентаризації забезпечення виплат відпусток: грудень не закрито",
            )
        })?;
    Ok(BTreeMap::from([(MONTH_CLOSING.to_string(), id)]))
}
