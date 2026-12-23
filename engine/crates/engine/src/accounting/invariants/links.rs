//! Typed data shared by the core's rules and closing checks: the link from a finding or a
//! diagnostic to an account card (`account_card` with its period, account and first subconto), and
//! the conversion of a typed record into the JSON of a key, of finding details or of link
//! parameters (`serde_json::to_value` of a `#[derive(Serialize)]` structure, which keeps the keys
//! in field order).

use chrono::NaiveDate;
use kernel::Id;
use serde::Serialize;
use serde_json::Value;

use crate::platform::closing::Link;

/// The JSON of a typed record (a structure of named fields never fails to serialize).
pub(crate) fn value<T: Serialize>(record: &T) -> Value {
    // saturate: a record that cannot be serialized gives no details (null in the JSON)
    serde_json::to_value(record).unwrap_or(Value::Null)
}

/// The parameters of the «Картка рахунку» report that a finding links to.
#[derive(Serialize)]
struct CardParams<'a> {
    org: &'a Id,
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
    account: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    sub1: Option<&'a str>,
}

/// The card of `account` for the days `from`–`to` (`None` leaves that end open).
pub(crate) fn account_card(
    org: &Id,
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
    account: &str,
) -> Link {
    card(org, from, to, account, None)
}

/// The card of `account` filtered by the value `sub1` of its first subconto.
pub(crate) fn account_card_of(
    org: &Id,
    from: NaiveDate,
    to: NaiveDate,
    account: &str,
    sub1: &str,
) -> Link {
    card(org, Some(from), Some(to), account, Some(sub1))
}

fn card(
    org: &Id,
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
    account: &str,
    sub1: Option<&str>,
) -> Link {
    Link::Report {
        code: "account_card".into(),
        params: value(&CardParams {
            org,
            from,
            to,
            account,
            sub1,
        }),
    }
}
