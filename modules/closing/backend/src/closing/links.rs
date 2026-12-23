//! The link from a diagnostic of a closing step, or from a finding of a rule of the module, to the
//! report «Картка рахунку» (`account_card`): its parameters as a typed record, with the keys in a
//! fixed order (`org`, `from`, `to`, `account`).

use engine::prelude::*;
use serde::Serialize;

/// The parameters of «Картка рахунку» a diagnostic links to.
#[derive(Serialize)]
struct CardParams<'a> {
    org: &'a Id,
    from: Option<Date>,
    to: Option<Date>,
    account: &'a str,
}

/// The card of `account` of the organization for the days `from`–`to` (`None` leaves that end
/// open).
pub fn account_card(
    org: &Id,
    from: impl Into<Option<Date>>,
    to: impl Into<Option<Date>>,
    account: &str,
) -> Link {
    Link::Report {
        code: engine::accounting::reports::AccountCard::CODE.into(),
        params: serde_json::to_value(CardParams {
            org,
            from: from.into(),
            to: to.into(),
            account,
        })
        // saturate: the parameters of a card are plain fields and always serialize
        .unwrap_or(Value::Null),
    }
}
